//! Connexion à la base SQLite et emplacement des données.
//!
//! La base vit dans `C:\ProgramData\MotoStock\stock.db`, jamais dans le dossier
//! d'installation : elle survit donc à la désinstallation du logiciel.

pub mod backup;
pub mod migrations;

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::error::AppResult;

pub const DATA_DIR_NAME: &str = "MotoStock";
pub const DB_FILE_NAME: &str = "stock.db";
pub const BACKUP_DIR_NAME: &str = "Backups";

/// Dossier des données : `%ProgramData%\MotoStock` (C:\ProgramData\MotoStock).
pub fn data_dir() -> PathBuf {
    let program_data = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    program_data.join(DATA_DIR_NAME)
}

/// Ouvre la base dans le dossier de données standard, en le créant au premier
/// lancement. Si la base existe déjà (réinstallation), elle est réutilisée.
pub fn open_default() -> AppResult<Connection> {
    let dir = data_dir();
    let first_launch = !dir.exists();
    fs::create_dir_all(&dir)?;
    if first_launch {
        grant_users_access(&dir);
    }
    open_in(&dir)
}

/// Ouvre (ou crée) `stock.db` dans `dir`, puis applique les migrations en attente.
pub fn open_in(dir: &Path) -> AppResult<Connection> {
    let backup_dir = dir.join(BACKUP_DIR_NAME);
    fs::create_dir_all(&backup_dir)?;

    let mut conn = Connection::open(dir.join(DB_FILE_NAME))?;
    configure(&conn)?;
    migrations::run(&mut conn, &backup_dir)?;
    Ok(conn)
}

/// Réglages appliqués à chaque connexion.
fn configure(conn: &Connection) -> AppResult<()> {
    // WAL + synchronous FULL : aucune transaction validée n'est perdue en cas
    // de coupure de courant.
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    // 32 Mo de cache : un catalogue de 50 000 pièces tient en mémoire, la
    // recherche ne dépend plus du disque. (Valeur négative = taille en Kio.)
    conn.pragma_update(None, "cache_size", -32_000)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

/// Donne aux utilisateurs Windows du poste le droit de lire et modifier le
/// dossier de données (section 6). Sans cela, seul le compte Windows qui a
/// lancé l'application la première fois pourrait écrire dans la base.
/// Au mieux : un échec n'empêche pas le démarrage.
#[cfg(windows)]
fn grant_users_access(dir: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // S-1-5-32-545 = groupe intégré « Utilisateurs », quelle que soit la langue de Windows.
    let _ = std::process::Command::new("icacls")
        .arg(dir)
        .args(["/grant", "*S-1-5-32-545:(OI)(CI)M"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

#[cfg(not(windows))]
fn grant_users_access(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dir_is_under_program_data() {
        let dir = data_dir();
        assert!(dir.ends_with(DATA_DIR_NAME));
        if let Some(program_data) = std::env::var_os("ProgramData") {
            assert!(dir.starts_with(program_data));
        }
    }

    #[test]
    fn open_creates_database_and_backup_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = open_in(tmp.path()).unwrap();

        assert!(tmp.path().join(DB_FILE_NAME).is_file());
        assert!(tmp.path().join(BACKUP_DIR_NAME).is_dir());

        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }

    #[test]
    fn reopening_keeps_existing_data() {
        let tmp = tempfile::tempdir().unwrap();
        {
            let conn = open_in(tmp.path()).unwrap();
            conn.execute("INSERT INTO categories (name) VALUES ('Freinage')", [])
                .unwrap();
        }
        // Relance de l'application : rien n'est recréé ni effacé.
        let conn = open_in(tmp.path()).unwrap();
        let categories: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))
            .unwrap();
        let profiles: i64 = conn
            .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
            .unwrap();
        let versions: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(categories, 1);
        assert_eq!(profiles, 3);
        assert_eq!(versions, 1);
        // Aucune copie de sécurité inutile quand il n'y a pas de migration à appliquer.
        assert_eq!(
            fs::read_dir(tmp.path().join(BACKUP_DIR_NAME)).unwrap().count(),
            0
        );
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let tmp = tempfile::tempdir().unwrap();
        let conn = open_in(tmp.path()).unwrap();
        let result = conn.execute(
            "INSERT INTO users (username, password_hash, profile_id) VALUES ('x', 'h', 999)",
            [],
        );
        assert!(result.is_err());
    }
}
