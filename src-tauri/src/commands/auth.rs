//! Connexion, déconnexion et session courante.

use rusqlite::{Connection, OptionalExtension};
use tauri::State;

use super::activity;
use crate::auth::password;
use crate::auth::session::{self, CurrentUser};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Nombre d'échecs consécutifs avant verrouillage (section 13.2).
pub const MAX_FAILED_ATTEMPTS: i64 = 5;
/// Durée du verrouillage temporaire.
pub const LOCK_MINUTES: i64 = 15;

fn bad_credentials() -> AppError {
    // Même message que l'identifiant existe ou non.
    AppError::Forbidden("Identifiant ou mot de passe incorrect.".into())
}

fn locked(minutes: i64) -> AppError {
    AppError::Forbidden(format!(
        "Compte verrouillé après {MAX_FAILED_ATTEMPTS} échecs de connexion. \
         Réessayez dans {minutes} minute(s)."
    ))
}

/// Vérifie l'identifiant et le mot de passe, et gère le verrouillage temporaire.
pub fn check_credentials(conn: &Connection, username: &str, password: &str) -> AppResult<CurrentUser> {
    let row: Option<(i64, String, Option<i64>)> = conn
        .query_row(
            "SELECT id, password_hash,
                    CASE WHEN locked_until IS NOT NULL
                              AND locked_until > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                         THEN CAST((julianday(locked_until) - julianday('now')) * 1440 AS INTEGER) + 1
                    END
             FROM users WHERE username = ?1 COLLATE NOCASE",
            [username.trim()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    let Some((user_id, hash, locked_minutes)) = row else {
        return Err(bad_credentials());
    };
    if let Some(minutes) = locked_minutes {
        return Err(locked(minutes));
    }

    if !password::verify_password(password, &hash) {
        conn.execute(
            "UPDATE users SET failed_attempts = failed_attempts + 1 WHERE id = ?1",
            [user_id],
        )?;
        let attempts: i64 =
            conn.query_row("SELECT failed_attempts FROM users WHERE id = ?1", [user_id], |r| r.get(0))?;
        if attempts >= MAX_FAILED_ATTEMPTS {
            conn.execute(
                &format!(
                    "UPDATE users SET failed_attempts = 0,
                            locked_until = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '+{LOCK_MINUTES} minutes')
                     WHERE id = ?1"
                ),
                [user_id],
            )?;
            activity::record(
                conn,
                Some(user_id),
                "auth.locked",
                &format!("Compte verrouillé {LOCK_MINUTES} minutes après {MAX_FAILED_ATTEMPTS} échecs de connexion"),
            )?;
            return Err(locked(LOCK_MINUTES));
        }
        return Err(bad_credentials());
    }

    conn.execute(
        "UPDATE users SET failed_attempts = 0, locked_until = NULL WHERE id = ?1",
        [user_id],
    )?;
    session::load_user(conn, user_id)?.ok_or_else(|| {
        AppError::Forbidden("Ce compte ou son profil est désactivé. Adressez-vous au propriétaire.".into())
    })
}

#[tauri::command]
pub fn login(state: State<'_, AppState>, username: String, password: String) -> AppResult<CurrentUser> {
    let conn = state.conn()?;
    let user = check_credentials(&conn, &username, &password)?;
    state.set_session(Some(user.id));
    // Sauvegarde quotidienne, si l'application est restée ouverte depuis la veille.
    let _ = super::backup::run_auto_backup(&conn, &state.data_dir);
    Ok(user)
}

#[tauri::command]
pub fn logout(state: State<'_, AppState>) -> AppResult<()> {
    state.set_session(None);
    Ok(())
}

/// Utilisateur connecté, avec ses permissions du moment. `null` si personne n'est connecté.
#[tauri::command]
pub fn current_session(state: State<'_, AppState>) -> AppResult<Option<CurrentUser>> {
    let conn = state.conn()?;
    let Some(user_id) = state.session_user() else {
        return Ok(None);
    };
    let user = session::load_user(&conn, user_id)?;
    if user.is_none() {
        // Compte ou profil désactivé entre-temps : la session est fermée.
        state.set_session(None);
    }
    Ok(user)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn login_succeeds_with_the_right_password() {
        let t = TestDb::new();
        let user = check_credentials(&t.conn, "patron", TEST_PASSWORD).unwrap();
        assert_eq!(user.id, t.owner);
        assert!(user.is_owner);
        assert_eq!(user.profile_name, "Propriétaire");
    }

    #[test]
    fn username_is_not_case_sensitive_but_password_is() {
        let t = TestDb::new();
        assert!(check_credentials(&t.conn, "  PATRON ", TEST_PASSWORD).is_ok());
        assert!(check_credentials(&t.conn, "patron", "MOTO-SECRET-42").is_err());
    }

    #[test]
    fn wrong_password_and_unknown_user_give_the_same_message() {
        let t = TestDb::new();
        let wrong = check_credentials(&t.conn, "patron", "mauvais-mot").unwrap_err();
        let unknown = check_credentials(&t.conn, "inconnu", TEST_PASSWORD).unwrap_err();
        assert_eq!(wrong.to_string(), unknown.to_string());
    }

    #[test]
    fn account_is_locked_after_five_failures() {
        let t = TestDb::new();
        for _ in 0..MAX_FAILED_ATTEMPTS - 1 {
            let e = check_credentials(&t.conn, "patron", "mauvais-mot").unwrap_err();
            assert!(e.to_string().contains("incorrect"));
        }
        let fifth = check_credentials(&t.conn, "patron", "mauvais-mot").unwrap_err();
        assert!(fifth.to_string().contains("verrouillé"));

        // Même le bon mot de passe est refusé pendant le verrouillage.
        let e = check_credentials(&t.conn, "patron", TEST_PASSWORD).unwrap_err();
        assert!(e.to_string().contains("verrouillé"));

        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'auth.locked'"), 1);
    }

    #[test]
    fn lock_is_temporary() {
        let t = TestDb::new();
        for _ in 0..MAX_FAILED_ATTEMPTS {
            let _ = check_credentials(&t.conn, "patron", "mauvais-mot");
        }
        // On simule la fin du délai.
        t.conn
            .execute("UPDATE users SET locked_until = '2000-01-01T00:00:00Z'", [])
            .unwrap();
        assert!(check_credentials(&t.conn, "patron", TEST_PASSWORD).is_ok());
        assert_eq!(t.count("SELECT COUNT(*) FROM users WHERE locked_until IS NOT NULL"), 0);
    }

    #[test]
    fn successful_login_resets_the_failure_counter() {
        let t = TestDb::new();
        for _ in 0..MAX_FAILED_ATTEMPTS - 1 {
            let _ = check_credentials(&t.conn, "patron", "mauvais-mot");
        }
        assert!(check_credentials(&t.conn, "patron", TEST_PASSWORD).is_ok());
        assert_eq!(t.count("SELECT failed_attempts FROM users"), 0);
        // Le compteur repart de zéro : quatre nouveaux échecs ne verrouillent pas.
        for _ in 0..MAX_FAILED_ATTEMPTS - 1 {
            let _ = check_credentials(&t.conn, "patron", "mauvais-mot");
        }
        assert!(check_credentials(&t.conn, "patron", TEST_PASSWORD).is_ok());
    }

    #[test]
    fn deactivated_account_cannot_log_in() {
        let t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        t.conn.execute("UPDATE users SET active = 0 WHERE id = ?1", [vendeur]).unwrap();
        let e = check_credentials(&t.conn, "vendeur1", TEST_PASSWORD).unwrap_err();
        assert!(e.to_string().contains("désactivé"));
    }
}
