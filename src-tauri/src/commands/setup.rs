//! Assistant de premier lancement : création du compte Propriétaire.
//!
//! Ces deux commandes sont les seules utilisables sans session, puisqu'aucun
//! compte n'existe encore. `setup_owner` se protège autrement : elle est
//! refusée dès qu'un utilisateur existe dans la base.

use rusqlite::{Connection, TransactionBehavior};
use serde::Serialize;
use tauri::State;

use crate::auth::password;
use crate::db::migrations;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub const MIN_USERNAME_LENGTH: usize = 3;
pub const MAX_USERNAME_LENGTH: usize = 50;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    /// Vrai tant qu'aucun compte n'existe : l'interface affiche alors l'assistant.
    pub needs_setup: bool,
    pub data_dir: String,
    pub schema_version: i64,
}

#[tauri::command]
pub fn app_status(state: State<'_, AppState>) -> AppResult<AppStatus> {
    let conn = state.conn()?;
    Ok(AppStatus {
        needs_setup: needs_setup(&conn)?,
        data_dir: state.data_dir.display().to_string(),
        schema_version: migrations::current_version(&conn)?,
    })
}

#[tauri::command]
pub fn setup_owner(state: State<'_, AppState>, username: String, password: String) -> AppResult<()> {
    let mut conn = state.conn()?;
    create_owner(&mut conn, &username, &password).map(|_| ())
}

/// Le premier lancement est terminé dès qu'un compte existe.
pub fn needs_setup(conn: &Connection) -> AppResult<bool> {
    let users: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
    Ok(users == 0)
}

/// Crée le compte Propriétaire. Refusé si un compte existe déjà.
/// Renvoie l'identifiant du nouvel utilisateur.
pub fn create_owner(conn: &mut Connection, username: &str, password: &str) -> AppResult<i64> {
    let username = username.trim();
    let length = username.chars().count();
    if !(MIN_USERNAME_LENGTH..=MAX_USERNAME_LENGTH).contains(&length) {
        return Err(AppError::Validation(format!(
            "L'identifiant doit contenir entre {MIN_USERNAME_LENGTH} et {MAX_USERNAME_LENGTH} caractères."
        )));
    }
    password::validate_password(password)?;

    // Refus rapide avant le hachage (volontairement coûteux) ; la vérification
    // qui fait foi est refaite plus bas, dans la transaction.
    if !needs_setup(conn)? {
        return Err(already_done());
    }
    let hash = password::hash_password(password)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !needs_setup(&tx)? {
        return Err(already_done());
    }
    let owner_profile_id: i64 = tx
        .query_row(
            "SELECT id FROM profiles WHERE is_system = 1 ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .map_err(|_| AppError::Internal("Le profil Propriétaire est introuvable dans la base.".into()))?;
    tx.execute(
        "INSERT INTO users (username, password_hash, profile_id) VALUES (?1, ?2, ?3)",
        rusqlite::params![username, hash, owner_profile_id],
    )?;
    let user_id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO activity_log (user_id, action, details) VALUES (?1, 'setup.owner_created', ?2)",
        rusqlite::params![user_id, format!("Création du compte Propriétaire « {username} »")],
    )?;
    tx.commit()?;
    Ok(user_id)
}

fn already_done() -> AppError {
    AppError::Forbidden(
        "La configuration initiale a déjà été effectuée : un compte existe déjà.".into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn test_db() -> (tempfile::TempDir, Connection) {
        let tmp = tempfile::tempdir().unwrap();
        let conn = db::open_in(tmp.path()).unwrap();
        (tmp, conn)
    }

    #[test]
    fn fresh_database_needs_setup() {
        let (_tmp, conn) = test_db();
        assert!(needs_setup(&conn).unwrap());
    }

    #[test]
    fn owner_is_created_with_the_system_profile_and_a_hashed_password() {
        let (_tmp, mut conn) = test_db();
        let id = create_owner(&mut conn, "  patron  ", "moto-secret-42").unwrap();

        let (username, hash, is_system, active): (String, String, i64, i64) = conn
            .query_row(
                "SELECT u.username, u.password_hash, p.is_system, u.active
                 FROM users u JOIN profiles p ON p.id = u.profile_id WHERE u.id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(username, "patron");
        assert_eq!(is_system, 1);
        assert_eq!(active, 1);
        assert_ne!(hash, "moto-secret-42");
        assert!(password::verify_password("moto-secret-42", &hash));

        assert!(!needs_setup(&conn).unwrap());

        let logged: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM activity_log WHERE action = 'setup.owner_created' AND user_id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(logged, 1);
    }

    #[test]
    fn setup_is_refused_once_an_account_exists() {
        let (_tmp, mut conn) = test_db();
        create_owner(&mut conn, "patron", "moto-secret-42").unwrap();

        let second = create_owner(&mut conn, "intrus", "autre-secret-99");
        assert!(matches!(second, Err(AppError::Forbidden(_))));

        let users: i64 = conn
            .query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
            .unwrap();
        assert_eq!(users, 1);
    }

    #[test]
    fn invalid_input_is_rejected_and_creates_nothing() {
        let (_tmp, mut conn) = test_db();
        assert!(matches!(
            create_owner(&mut conn, "ab", "moto-secret-42"),
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            create_owner(&mut conn, "   ", "moto-secret-42"),
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            create_owner(&mut conn, "patron", "court"),
            Err(AppError::Validation(_))
        ));
        assert!(needs_setup(&conn).unwrap());
    }

    /// Validation de l'étape 1 : relancer l'application ne recrée rien.
    #[test]
    fn owner_survives_an_application_restart() {
        let tmp = tempfile::tempdir().unwrap();
        {
            let mut conn = db::open_in(tmp.path()).unwrap();
            create_owner(&mut conn, "patron", "moto-secret-42").unwrap();
        }
        let conn = db::open_in(tmp.path()).unwrap();
        assert!(!needs_setup(&conn).unwrap());
        let users: i64 = conn
            .query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
            .unwrap();
        assert_eq!(users, 1);
    }
}
