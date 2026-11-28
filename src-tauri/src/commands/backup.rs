//! Sauvegarde et restauration (section 7), réservées à `backup.manage`.
//!
//! Seule exception : quand la base ne peut pas être ouverte au démarrage
//! (fichier endommagé), personne ne peut se connecter ; la liste des
//! sauvegardes et la restauration sont alors proposées sans session.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::State;

use super::activity;
use crate::auth::{permissions, session};
use crate::db::backup::{self, BackupFile};
use crate::db::BACKUP_DIR_NAME;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const KEY_DIR: &str = "backup.dir";
const KEY_KEEP: &str = "backup.keep";
pub const DEFAULT_KEEP: i64 = 14;
const MIN_KEEP: i64 = 7;
const MAX_KEEP: i64 = 30;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BackupSettings {
    /// Dossier des sauvegardes automatiques et manuelles.
    pub dir: String,
    /// Nombre de sauvegardes automatiques conservées (7 à 30).
    pub keep: i64,
    /// Dossier utilisé si aucun autre n'est choisi : `…\MotoStock\Backups`.
    pub default_dir: String,
}

fn read(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

fn write(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

fn default_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(BACKUP_DIR_NAME)
}

/// Lit les réglages, sans vérification de permission (usage interne).
pub fn load_settings(conn: &Connection, data_dir: &Path) -> AppResult<BackupSettings> {
    let default = default_dir(data_dir).display().to_string();
    Ok(BackupSettings {
        dir: read(conn, KEY_DIR)?.filter(|d| !d.trim().is_empty()).unwrap_or_else(|| default.clone()),
        keep: read(conn, KEY_KEEP)?
            .and_then(|v| v.parse().ok())
            .filter(|k| (MIN_KEEP..=MAX_KEEP).contains(k))
            .unwrap_or(DEFAULT_KEEP),
        default_dir: default,
    })
}

pub fn get_settings(conn: &Connection, session: Option<i64>, data_dir: &Path) -> AppResult<BackupSettings> {
    session::authorize(conn, session, permissions::BACKUP_MANAGE)?;
    load_settings(conn, data_dir)
}

/// Choisit le dossier des sauvegardes (vide : dossier par défaut) et le nombre de copies gardées.
pub fn update_settings(
    conn: &Connection,
    session: Option<i64>,
    data_dir: &Path,
    dir: &str,
    keep: i64,
) -> AppResult<BackupSettings> {
    let actor = session::authorize(conn, session, permissions::BACKUP_MANAGE)?;
    if !(MIN_KEEP..=MAX_KEEP).contains(&keep) {
        return Err(AppError::Validation(format!(
            "Le nombre de sauvegardes conservées doit être compris entre {MIN_KEEP} et {MAX_KEEP}."
        )));
    }
    let dir = dir.trim();
    if !dir.is_empty() {
        // Le dossier doit exister (ou pouvoir être créé) et accepter l'écriture.
        let path = Path::new(dir);
        let probe = path.join(".motostock-test");
        let writable = std::fs::create_dir_all(path)
            .and_then(|_| std::fs::write(&probe, b"ok"))
            .and_then(|_| std::fs::remove_file(&probe));
        if writable.is_err() {
            return Err(AppError::Validation(format!(
                "Impossible d'écrire dans le dossier « {dir} ». Choisissez un autre emplacement."
            )));
        }
    }
    write(conn, KEY_DIR, dir)?;
    write(conn, KEY_KEEP, &keep.to_string())?;
    let saved = load_settings(conn, data_dir)?;
    activity::record(
        conn,
        Some(actor.id),
        "backup.settings",
        &format!("Sauvegardes : dossier « {} », {} copies automatiques conservées", saved.dir, saved.keep),
    )?;
    Ok(saved)
}

pub fn list(conn: &Connection, session: Option<i64>, data_dir: &Path) -> AppResult<Vec<BackupFile>> {
    session::authorize(conn, session, permissions::BACKUP_MANAGE)?;
    backup::list_backups(Path::new(&load_settings(conn, data_dir)?.dir))
}

/// « Sauvegarder maintenant » : dans le dossier des sauvegardes, ou dans
/// `target_dir` (clé USB, autre dossier). Renvoie le chemin du fichier créé.
pub fn backup_now(
    conn: &Connection,
    session: Option<i64>,
    data_dir: &Path,
    target_dir: Option<&str>,
) -> AppResult<String> {
    let actor = session::authorize(conn, session, permissions::BACKUP_MANAGE)?;
    let dir = match target_dir.map(str::trim).filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(load_settings(conn, data_dir)?.dir),
    };
    // Le journal est écrit avant la copie pour figurer dans la sauvegarde elle-même.
    activity::record(
        conn,
        Some(actor.id),
        "backup.created",
        &format!("Sauvegarde manuelle dans « {} »", dir.display()),
    )?;
    let file = backup::create_backup(conn, &dir, backup::MANUAL_PREFIX).map_err(|e| {
        AppError::Validation(format!("La sauvegarde dans « {} » a échoué : {e}", dir.display()))
    })?;
    Ok(file.display().to_string())
}

/// Sauvegarde automatique quotidienne. Appelée au démarrage et à chaque
/// connexion ; ne fait rien si la copie du jour existe déjà.
pub fn run_auto_backup(conn: &Connection, data_dir: &Path) -> AppResult<Option<PathBuf>> {
    let settings = load_settings(conn, data_dir)?;
    backup::auto_backup(conn, Path::new(&settings.dir), settings.keep as usize)
}

/// Avant une restauration : vérifie la permission, la sauvegarde choisie, puis
/// fait une copie de sécurité de la base actuelle. Renvoie le chemin de cette copie.
pub fn prepare_restore(
    conn: &Connection,
    session: Option<i64>,
    data_dir: &Path,
    backup_path: &Path,
) -> AppResult<PathBuf> {
    session::authorize(conn, session, permissions::BACKUP_MANAGE)?;
    backup::verify_backup_file(backup_path)?;
    backup::create_backup(conn, &default_dir(data_dir), backup::BEFORE_RESTORE_PREFIX)
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_backup_settings(state: State<'_, AppState>) -> AppResult<BackupSettings> {
    let conn = state.conn()?;
    get_settings(&conn, state.session_user(), &state.data_dir)
}

#[tauri::command]
pub fn update_backup_settings(state: State<'_, AppState>, dir: String, keep: i64) -> AppResult<BackupSettings> {
    let conn = state.conn()?;
    update_settings(&conn, state.session_user(), &state.data_dir, &dir, keep)
}

#[tauri::command]
pub fn list_backups(state: State<'_, AppState>) -> AppResult<Vec<BackupFile>> {
    let conn = state.conn()?;
    list(&conn, state.session_user(), &state.data_dir)
}

#[tauri::command]
pub fn create_backup_now(state: State<'_, AppState>, target_dir: Option<String>) -> AppResult<String> {
    let conn = state.conn()?;
    backup_now(&conn, state.session_user(), &state.data_dir, target_dir.as_deref())
}

/// Sauvegardes disponibles quand la base est inutilisable. Refusée en temps normal.
#[tauri::command]
pub fn list_recovery_backups(state: State<'_, AppState>) -> AppResult<Vec<BackupFile>> {
    if state.db_error().is_none() {
        return Err(AppError::Forbidden(
            "La base de données fonctionne : connectez-vous pour gérer les sauvegardes.".into(),
        ));
    }
    backup::list_backups(&default_dir(&state.data_dir))
}

/// Restaure une sauvegarde. La base actuelle est d'abord copiée dans le
/// dossier `Backups`. Après la restauration, il faut se reconnecter.
#[tauri::command]
pub fn restore_backup(state: State<'_, AppState>, path: String) -> AppResult<()> {
    let backup_path = PathBuf::from(&path);
    let recovery = state.db_error().is_some();

    let safety_copy = if recovery {
        // Base illisible : personne ne peut être connecté. On met de côté les fichiers abîmés.
        backup::verify_backup_file(&backup_path)?;
        backup::preserve_damaged(&state.data_dir, &default_dir(&state.data_dir))?;
        None
    } else {
        let conn = state.conn()?;
        Some(prepare_restore(&conn, state.session_user(), &state.data_dir, &backup_path)?)
    };

    // On ferme la connexion actuelle le temps de remplacer le fichier.
    let mut guard = state.raw_db();
    let old = std::mem::replace(&mut *guard, Connection::open_in_memory()?);
    let _ = old.close();

    match backup::restore(&state.data_dir, &backup_path) {
        Ok(restored) => {
            activity::record(
                &restored,
                None,
                "backup.restored",
                &format!(
                    "Base restaurée depuis « {} »{}",
                    backup_path.display(),
                    safety_copy
                        .map(|p| format!(" ; copie de sécurité de la base précédente : « {} »", p.display()))
                        .unwrap_or_default()
                ),
            )?;
            *guard = restored;
            drop(guard);
            state.set_db_error(None);
            state.set_session(None);
            Ok(())
        }
        Err(error) => {
            // La restauration a échoué : on rouvre ce qui est en place.
            match backup::open_checked(&state.data_dir) {
                Ok(conn) => *guard = conn,
                Err(reopen) => {
                    drop(guard);
                    state.set_db_error(Some(format!("Impossible d'ouvrir la base de données : {reopen}")));
                }
            }
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn backups_are_reserved_to_backup_manage() {
        let t = TestDb::new();
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));
        let dir = t.dir().to_path_buf();

        assert!(matches!(backup_now(&t.conn, vendeur, &dir, None), Err(AppError::Forbidden(_))));
        assert!(matches!(list(&t.conn, vendeur, &dir), Err(AppError::Forbidden(_))));
        assert!(get_settings(&t.conn, vendeur, &dir).is_err());
        assert!(update_settings(&t.conn, vendeur, &dir, "", 10).is_err());
        assert!(backup_now(&t.conn, None, &dir, None).is_err());
        assert!(backup::list_backups(&dir.join(BACKUP_DIR_NAME)).unwrap().is_empty());
    }

    #[test]
    fn manual_backup_goes_to_the_backup_folder_or_to_a_chosen_folder() {
        let t = TestDb::new();
        let owner = Some(t.owner);
        let dir = t.dir().to_path_buf();

        let first = backup_now(&t.conn, owner, &dir, None).unwrap();
        assert!(Path::new(&first).starts_with(dir.join(BACKUP_DIR_NAME)));
        assert_eq!(list(&t.conn, owner, &dir).unwrap().len(), 1);

        // Vers un autre dossier (clé USB).
        let usb = tempfile::tempdir().unwrap();
        let second = backup_now(&t.conn, owner, &dir, Some(usb.path().to_str().unwrap())).unwrap();
        assert!(Path::new(&second).starts_with(usb.path()));
        assert!(backup::verify_backup_file(Path::new(&second)).is_ok());
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'backup.created'"), 2);
    }

    #[test]
    fn backup_folder_and_retention_are_configurable() {
        let t = TestDb::new();
        let owner = Some(t.owner);
        let dir = t.dir().to_path_buf();
        let defaults = get_settings(&t.conn, owner, &dir).unwrap();
        assert_eq!(defaults.keep, DEFAULT_KEEP);
        assert_eq!(defaults.dir, defaults.default_dir);

        let custom = tempfile::tempdir().unwrap();
        let wanted = custom.path().join("MotoStock");
        let saved = update_settings(&t.conn, owner, &dir, wanted.to_str().unwrap(), 30).unwrap();
        assert_eq!((saved.dir.as_str(), saved.keep), (wanted.to_str().unwrap(), 30));
        assert!(wanted.is_dir(), "le dossier choisi est créé");

        // La sauvegarde automatique utilise le dossier choisi.
        let created = run_auto_backup(&t.conn, &dir).unwrap().unwrap();
        assert!(created.starts_with(&wanted));
        assert_eq!(run_auto_backup(&t.conn, &dir).unwrap(), None);

        assert!(update_settings(&t.conn, owner, &dir, "", 6).is_err());
        assert!(update_settings(&t.conn, owner, &dir, "", 31).is_err());
        // Dossier vide : retour au dossier par défaut.
        assert_eq!(update_settings(&t.conn, owner, &dir, "  ", 7).unwrap().dir, defaults.default_dir);
    }

    #[test]
    fn restore_is_checked_and_makes_a_safety_copy_first() {
        let t = TestDb::new();
        let owner = Some(t.owner);
        let dir = t.dir().to_path_buf();
        let saved = PathBuf::from(backup_now(&t.conn, owner, &dir, None).unwrap());
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));

        assert!(matches!(prepare_restore(&t.conn, vendeur, &dir, &saved), Err(AppError::Forbidden(_))));
        assert!(prepare_restore(&t.conn, owner, &dir, &dir.join("absent.db")).is_err());
        let before = backup::list_backups(&dir.join(BACKUP_DIR_NAME)).unwrap().len();
        assert_eq!(before, 1, "aucune copie de sécurité tant que la restauration est refusée");

        let safety = prepare_restore(&t.conn, owner, &dir, &saved).unwrap();
        assert!(safety.file_name().unwrap().to_str().unwrap().starts_with(backup::BEFORE_RESTORE_PREFIX));
        // La copie de sécurité contient le compte créé après la sauvegarde.
        let copy = Connection::open(&safety).unwrap();
        let users: i64 = copy.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).unwrap();
        assert_eq!(users, 2);
    }
}
