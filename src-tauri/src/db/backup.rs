//! Sauvegardes de la base (section 7) : copies cohérentes, rotation des copies
//! automatiques, vérification d'intégrité et restauration.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use super::{migrations, open_in, DB_FILE_NAME};
use crate::error::{AppError, AppResult};

pub const AUTO_PREFIX: &str = "stock-auto-";
pub const MANUAL_PREFIX: &str = "stock-manuelle-";
pub const BEFORE_RESTORE_PREFIX: &str = "stock-avant-restauration-";
pub const DAMAGED_PREFIX: &str = "stock-endommagee-";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    pub name: String,
    pub path: String,
    pub size: u64,
    /// Date de modification, en secondes depuis 1970 (UTC).
    pub modified: i64,
}

/// Vérifie l'intégrité de la base ouverte.
pub fn check_integrity(conn: &Connection) -> AppResult<()> {
    let result: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if result != "ok" {
        return Err(AppError::Internal(format!(
            "La base de données est endommagée ({result})."
        )));
    }
    Ok(())
}

/// Ouvre la base de `dir`, applique les migrations et vérifie son intégrité.
pub fn open_checked(dir: &Path) -> AppResult<Connection> {
    let conn = open_in(dir)?;
    check_integrity(&conn)?;
    Ok(conn)
}

/// Horodatage local `AAAAMMJJ-HHMMSS` pour les noms de fichiers.
fn timestamp(format: &str) -> AppResult<String> {
    let conn = Connection::open_in_memory()?;
    Ok(conn.query_row("SELECT strftime(?1, 'now', 'localtime')", [format], |r| r.get(0))?)
}

/// Premier chemin libre de la forme `dir/prefixNOM.db`, `dir/prefixNOM-2.db`, …
fn free_path(dir: &Path, stem: &str) -> PathBuf {
    let mut path = dir.join(format!("{stem}.db"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem}-{n}.db"));
        n += 1;
    }
    path
}

/// Écrit une copie cohérente de la base ouverte (journal WAL compris) dans `dir`.
pub fn create_backup(conn: &Connection, dir: &Path, prefix: &str) -> AppResult<PathBuf> {
    fs::create_dir_all(dir)?;
    let target = free_path(dir, &format!("{prefix}{}", timestamp("%Y%m%d-%H%M%S")?));
    let target_str = target
        .to_str()
        .ok_or_else(|| AppError::Internal("Chemin de sauvegarde invalide.".into()))?;
    conn.execute("VACUUM INTO ?1", [target_str])?;
    Ok(target)
}

/// Sauvegarde automatique quotidienne : une copie par jour, en gardant les
/// `keep` plus récentes. Renvoie le fichier créé, ou `None` si la copie du
/// jour existe déjà.
pub fn auto_backup(conn: &Connection, dir: &Path, keep: usize) -> AppResult<Option<PathBuf>> {
    fs::create_dir_all(dir)?;
    let target = dir.join(format!("{AUTO_PREFIX}{}.db", timestamp("%Y%m%d")?));
    if target.exists() {
        return Ok(None);
    }
    let target_str = target
        .to_str()
        .ok_or_else(|| AppError::Internal("Chemin de sauvegarde invalide.".into()))?;
    conn.execute("VACUUM INTO ?1", [target_str])?;

    // Rotation : les noms contiennent la date, l'ordre alphabétique est l'ordre chronologique.
    let mut autos: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(AUTO_PREFIX) && n.ends_with(".db"))
        })
        .collect();
    autos.sort();
    let excess = autos.len().saturating_sub(keep.max(1));
    for old in &autos[..excess] {
        let _ = fs::remove_file(old);
    }
    Ok(Some(target))
}

/// Fichiers de sauvegarde présents dans `dir`, du plus récent au plus ancien.
pub fn list_backups(dir: &Path) -> AppResult<Vec<BackupFile>> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(files);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        if !name.to_lowercase().ends_with(".db") || name == DB_FILE_NAME {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        files.push(BackupFile { name, path: path.display().to_string(), size: meta.len(), modified });
    }
    files.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.name.cmp(&a.name)));
    Ok(files)
}

/// Vérifie qu'un fichier est une sauvegarde MotoStock saine et utilisable par
/// cette version du logiciel. Renvoie sa version de schéma.
pub fn verify_backup_file(path: &Path) -> AppResult<i64> {
    let invalid = || {
        AppError::Validation(format!(
            "« {} » n'est pas une sauvegarde MotoStock utilisable.",
            path.display()
        ))
    };
    if !path.is_file() {
        return Err(AppError::Validation(format!("Fichier introuvable : {}", path.display())));
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|_| invalid())?;
    let healthy = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
        .map_err(|_| invalid())?;
    if healthy != "ok" {
        return Err(AppError::Validation(format!(
            "La sauvegarde « {} » est endommagée : elle ne peut pas être restaurée.",
            path.display()
        )));
    }
    let version = migrations::current_version(&conn).map_err(|_| invalid())?;
    let has_users: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'users')",
            [],
            |r| r.get(0),
        )
        .map_err(|_| invalid())?;
    if version == 0 || !has_users {
        return Err(invalid());
    }
    if version > migrations::latest_version() {
        return Err(AppError::Validation(
            "Cette sauvegarde vient d'une version plus récente de MotoStock. Installez d'abord la dernière version."
                .into(),
        ));
    }
    Ok(version)
}

/// Met de côté les fichiers de la base actuelle sans passer par SQLite, quand
/// elle est trop endommagée pour être lue.
pub fn preserve_damaged(data_dir: &Path, backup_dir: &Path) -> AppResult<()> {
    fs::create_dir_all(backup_dir)?;
    let stamp = timestamp("%Y%m%d-%H%M%S")?;
    for suffix in ["", "-wal", "-shm"] {
        let source = data_dir.join(format!("{DB_FILE_NAME}{suffix}"));
        if source.exists() {
            fs::copy(&source, backup_dir.join(format!("{DAMAGED_PREFIX}{stamp}.db{suffix}")))?;
        }
    }
    Ok(())
}

/// Remplace la base de `data_dir` par la sauvegarde `backup`, puis l'ouvre.
///
/// La connexion à la base actuelle doit être fermée, et sa copie de sécurité
/// déjà faite par l'appelant. Si la sauvegarde date d'une version plus
/// ancienne, les migrations sont appliquées à l'ouverture.
pub fn restore(data_dir: &Path, backup: &Path) -> AppResult<Connection> {
    verify_backup_file(backup)?;
    let database = data_dir.join(DB_FILE_NAME);
    if backup.canonicalize().ok() == database.canonicalize().ok() && database.exists() {
        return Err(AppError::Validation(
            "Ce fichier est la base en cours d'utilisation, pas une sauvegarde.".into(),
        ));
    }
    // Copie d'abord à côté : la base actuelle n'est retirée que si la copie a réussi.
    let staging = data_dir.join(format!("{DB_FILE_NAME}.restauration"));
    fs::copy(backup, &staging)?;
    for suffix in ["", "-wal", "-shm"] {
        let old = data_dir.join(format!("{DB_FILE_NAME}{suffix}"));
        if old.exists() {
            fs::remove_file(&old)?;
        }
    }
    fs::rename(&staging, &database)?;
    open_checked(data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::BACKUP_DIR_NAME;

    fn names(conn: &Connection) -> Vec<String> {
        conn.prepare("SELECT name FROM brands ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Validation de l'étape 9 : restaurer une copie rend exactement les données sauvegardées.
    #[test]
    fn restoring_a_backup_gives_back_exactly_the_saved_data() {
        let tmp = tempfile::tempdir().unwrap();
        let backups = tmp.path().join(BACKUP_DIR_NAME);
        let conn = open_checked(tmp.path()).unwrap();
        conn.execute_batch("INSERT INTO brands (name) VALUES ('Yamaha'), ('Honda');").unwrap();
        let saved = create_backup(&conn, &backups, MANUAL_PREFIX).unwrap();
        assert!(saved.file_name().unwrap().to_str().unwrap().starts_with(MANUAL_PREFIX));

        // La base continue de vivre après la sauvegarde.
        conn.execute_batch("DELETE FROM brands WHERE name = 'Honda'; INSERT INTO brands (name) VALUES ('Suzuki');")
            .unwrap();
        assert_eq!(names(&conn), vec!["Suzuki", "Yamaha"]);

        // Copie de sécurité de l'état actuel, fermeture, puis restauration.
        let safety = create_backup(&conn, &backups, BEFORE_RESTORE_PREFIX).unwrap();
        drop(conn);
        let restored = restore(tmp.path(), &saved).unwrap();
        assert_eq!(names(&restored), vec!["Honda", "Yamaha"]);
        assert_eq!(migrations::current_version(&restored).unwrap(), migrations::latest_version());

        // La copie de sécurité contient bien l'état d'avant la restauration.
        let safety_conn = Connection::open(&safety).unwrap();
        assert_eq!(names(&safety_conn), vec!["Suzuki", "Yamaha"]);
        // La sauvegarde utilisée n'a pas été modifiée et reste réutilisable.
        assert!(verify_backup_file(&saved).is_ok());
    }

    #[test]
    fn backup_includes_changes_still_in_the_wal_journal() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = open_checked(tmp.path()).unwrap();
        conn.execute("INSERT INTO brands (name) VALUES ('Kawasaki')", []).unwrap();
        // Le journal WAL n'a pas encore été reversé dans le fichier principal.
        assert!(tmp.path().join("stock.db-wal").exists());
        let saved = create_backup(&conn, tmp.path(), MANUAL_PREFIX).unwrap();
        assert_eq!(names(&Connection::open(saved).unwrap()), vec!["Kawasaki"]);
    }

    #[test]
    fn automatic_backup_runs_once_a_day_and_keeps_the_latest_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let backups = tmp.path().join(BACKUP_DIR_NAME);
        let conn = open_checked(tmp.path()).unwrap();
        // D'anciennes copies automatiques et une copie manuelle sont déjà là.
        for day in ["20260101", "20260102", "20260103", "20260104"] {
            fs::write(backups.join(format!("{AUTO_PREFIX}{day}.db")), b"ancienne").unwrap();
        }
        fs::write(backups.join(format!("{MANUAL_PREFIX}20250101-120000.db")), b"manuelle").unwrap();

        let created = auto_backup(&conn, &backups, 3).unwrap().expect("première copie du jour");
        assert!(verify_backup_file(&created).is_ok());
        assert_eq!(auto_backup(&conn, &backups, 3).unwrap(), None, "une seule copie par jour");

        let mut remaining: Vec<String> = fs::read_dir(&backups)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        remaining.sort();
        // Les 3 copies automatiques les plus récentes restent ; la copie manuelle n'est jamais supprimée.
        assert_eq!(remaining.len(), 4);
        assert_eq!(remaining[0], format!("{AUTO_PREFIX}20260103.db"));
        assert_eq!(remaining[1], format!("{AUTO_PREFIX}20260104.db"));
        assert!(remaining[3].starts_with(MANUAL_PREFIX));
    }

    #[test]
    fn backups_are_listed_newest_first() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = open_checked(tmp.path()).unwrap();
        let backups = tmp.path().join(BACKUP_DIR_NAME);
        let first = create_backup(&conn, &backups, MANUAL_PREFIX).unwrap();
        let second = create_backup(&conn, &backups, MANUAL_PREFIX).unwrap();
        assert_ne!(first, second, "deux sauvegardes dans la même seconde ont des noms différents");
        fs::write(backups.join("notes.txt"), b"pas une sauvegarde").unwrap();

        let files = list_backups(&backups).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|f| f.size > 0 && f.name.ends_with(".db")));
        assert!(list_backups(&tmp.path().join("absent")).unwrap().is_empty());
        // La base elle-même n'est jamais proposée comme sauvegarde.
        assert!(list_backups(tmp.path()).unwrap().is_empty());
    }

    #[test]
    fn invalid_files_are_refused_and_the_current_database_is_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = open_checked(tmp.path()).unwrap();
        conn.execute("INSERT INTO brands (name) VALUES ('Yamaha')", []).unwrap();
        drop(conn);

        let garbage = tmp.path().join("faux.db");
        fs::write(&garbage, b"ceci n'est pas une base SQLite").unwrap();
        let other_db = tmp.path().join("autre.db");
        Connection::open(&other_db).unwrap().execute_batch("CREATE TABLE t (x);").unwrap();

        assert!(restore(tmp.path(), &garbage).is_err());
        assert!(restore(tmp.path(), &other_db).is_err(), "base SQLite qui n'est pas MotoStock");
        assert!(restore(tmp.path(), &tmp.path().join("absent.db")).is_err());
        assert!(restore(tmp.path(), &tmp.path().join(DB_FILE_NAME)).is_err(), "la base elle-même");

        let conn = open_checked(tmp.path()).unwrap();
        assert_eq!(names(&conn), vec!["Yamaha"]);
    }

    #[test]
    fn older_backup_is_migrated_when_restored() {
        let tmp = tempfile::tempdir().unwrap();
        // Une sauvegarde faite avec la version 1 du schéma.
        let old_dir = tmp.path().join("ancien");
        fs::create_dir_all(&old_dir).unwrap();
        let old_backup = old_dir.join("stock-v1.db");
        {
            let conn = Connection::open(&old_backup).unwrap();
            conn.execute_batch(migrations::MIGRATIONS[0].1).unwrap();
            conn.execute_batch("INSERT INTO schema_version (version) VALUES (1); INSERT INTO brands (name) VALUES ('Yamaha');")
                .unwrap();
        }
        assert_eq!(verify_backup_file(&old_backup).unwrap(), 1);

        let data = tmp.path().join("donnees");
        drop(open_checked(&data).unwrap());
        let restored = restore(&data, &old_backup).unwrap();
        assert_eq!(migrations::current_version(&restored).unwrap(), migrations::latest_version());
        assert_eq!(names(&restored), vec!["Yamaha"]);
    }

    #[test]
    fn damaged_database_is_detected_and_can_be_set_aside() {
        let tmp = tempfile::tempdir().unwrap();
        let backups = tmp.path().join(BACKUP_DIR_NAME);
        let conn = open_checked(tmp.path()).unwrap();
        let rows: Vec<String> = (0..400).map(|i| format!("('Marque {i:04} {}')", "x".repeat(200))).collect();
        conn.execute_batch(&format!("INSERT INTO brands (name) VALUES {};", rows.join(","))).unwrap();
        let saved = create_backup(&conn, &backups, MANUAL_PREFIX).unwrap();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
        drop(conn);

        // On écrase le milieu du fichier : la base est corrompue.
        let database = tmp.path().join(DB_FILE_NAME);
        let mut bytes = fs::read(&database).unwrap();
        let (start, end) = (bytes.len() / 3, bytes.len() * 2 / 3);
        bytes[start..end].fill(0xAB);
        fs::write(&database, &bytes).unwrap();
        assert!(open_checked(tmp.path()).is_err(), "la corruption doit être détectée au démarrage");

        // Reprise : la base abîmée est mise de côté, puis la sauvegarde est restaurée.
        preserve_damaged(tmp.path(), &backups).unwrap();
        assert!(fs::read_dir(&backups)
            .unwrap()
            .any(|e| e.unwrap().file_name().to_string_lossy().starts_with(DAMAGED_PREFIX)));
        let restored = restore(tmp.path(), &saved).unwrap();
        let count: i64 = restored.query_row("SELECT COUNT(*) FROM brands", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 400);
    }
}
