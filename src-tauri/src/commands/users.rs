//! Gestion des comptes utilisateurs (section 13).
//!
//! Chaque fonction vérifie elle-même la session et la permission `users.manage`.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::Serialize;
use tauri::State;

use super::activity;
use crate::auth::{self, password, permissions, session};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: i64,
    pub username: String,
    pub profile_id: i64,
    pub profile_name: String,
    pub is_owner: bool,
    pub active: bool,
    /// Verrouillé temporairement après trop d'échecs de connexion.
    pub locked: bool,
    pub created_at: String,
}

struct UserRow {
    username: String,
    profile_id: i64,
    is_owner: bool,
    active: bool,
}

fn fetch_row(conn: &Connection, id: i64) -> AppResult<UserRow> {
    conn.query_row(
        "SELECT u.username, u.profile_id, p.is_system, u.active
         FROM users u JOIN profiles p ON p.id = u.profile_id WHERE u.id = ?1",
        [id],
        |r| {
            Ok(UserRow {
                username: r.get(0)?,
                profile_id: r.get(1)?,
                is_owner: r.get::<_, i64>(2)? != 0,
                active: r.get::<_, i64>(3)? != 0,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::Validation("Utilisateur introuvable.".into()))
}

/// Renvoie (nom, profil intégré ?) d'un profil utilisable pour un compte.
fn usable_profile(conn: &Connection, profile_id: i64) -> AppResult<(String, bool)> {
    let row: Option<(String, i64, i64)> = conn
        .query_row(
            "SELECT name, is_system, active FROM profiles WHERE id = ?1",
            [profile_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    match row {
        None => Err(AppError::Validation("Profil introuvable.".into())),
        Some((name, _, 0)) => Err(AppError::Validation(format!(
            "Le profil « {name} » est désactivé : impossible de l'affecter à un compte."
        ))),
        Some((name, is_system, _)) => Ok((name, is_system != 0)),
    }
}

fn ensure_username_free(conn: &Connection, username: &str, except_id: Option<i64>) -> AppResult<()> {
    let taken: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM users WHERE username = ?1 COLLATE NOCASE AND id IS NOT ?2)",
        rusqlite::params![username, except_id],
        |r| r.get(0),
    )?;
    if taken {
        return Err(AppError::Validation(format!(
            "L'identifiant « {username} » est déjà utilisé."
        )));
    }
    Ok(())
}

/// Règle 13.2 : il reste toujours au moins un compte Propriétaire actif.
/// À appeler avant de désactiver ou de rétrograder le compte `user_id`.
fn ensure_not_last_owner(tx: &Transaction, user_id: i64) -> AppResult<()> {
    let other_active_owners: i64 = tx.query_row(
        "SELECT COUNT(*) FROM users u JOIN profiles p ON p.id = u.profile_id
         WHERE p.is_system = 1 AND u.active = 1 AND u.id <> ?1",
        [user_id],
        |r| r.get(0),
    )?;
    if other_active_owners == 0 {
        return Err(AppError::Forbidden(
            "Action refusée : il doit toujours rester au moins un compte Propriétaire actif.".into(),
        ));
    }
    Ok(())
}

pub fn list(conn: &Connection, session: Option<i64>) -> AppResult<Vec<User>> {
    session::authorize(conn, session, permissions::USERS_MANAGE)?;
    let mut stmt = conn.prepare(
        "SELECT u.id, u.username, p.id, p.name, p.is_system, u.active,
                u.locked_until IS NOT NULL AND u.locked_until > strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
                u.created_at
         FROM users u JOIN profiles p ON p.id = u.profile_id
         ORDER BY u.username COLLATE NOCASE",
    )?;
    let users = stmt
        .query_map([], |r| {
            Ok(User {
                id: r.get(0)?,
                username: r.get(1)?,
                profile_id: r.get(2)?,
                profile_name: r.get(3)?,
                is_owner: r.get::<_, i64>(4)? != 0,
                active: r.get::<_, i64>(5)? != 0,
                locked: r.get::<_, i64>(6)? != 0,
                created_at: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(users)
}

pub fn create(
    conn: &mut Connection,
    session: Option<i64>,
    username: &str,
    new_password: &str,
    profile_id: i64,
) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::USERS_MANAGE)?;
    let username = auth::validate_username(username)?;
    password::validate_password(new_password)?;
    ensure_username_free(conn, username, None)?;
    let (profile_name, _) = usable_profile(conn, profile_id)?;
    let hash = password::hash_password(new_password)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_username_free(&tx, username, None)?;
    tx.execute(
        "INSERT INTO users (username, password_hash, profile_id) VALUES (?1, ?2, ?3)",
        rusqlite::params![username, hash, profile_id],
    )?;
    let id = tx.last_insert_rowid();
    activity::record(
        &tx,
        Some(actor.id),
        "user.created",
        &format!("Compte « {username} » créé avec le profil « {profile_name} »"),
    )?;
    tx.commit()?;
    Ok(id)
}

/// Modifie l'identifiant et le profil d'un compte.
pub fn update(
    conn: &mut Connection,
    session: Option<i64>,
    id: i64,
    username: &str,
    profile_id: i64,
) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::USERS_MANAGE)?;
    let before = fetch_row(conn, id)?;
    let username = auth::validate_username(username)?;
    let profile_changes = before.profile_id != profile_id;
    if profile_changes && actor.id == id {
        return Err(AppError::Forbidden(
            "Vous ne pouvez pas modifier votre propre profil.".into(),
        ));
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_username_free(&tx, username, Some(id))?;
    let mut details = format!("Compte « {} »", before.username);
    if before.username != username {
        details.push_str(&format!(" renommé « {username} »"));
    }
    if profile_changes {
        let (new_profile, new_is_owner) = usable_profile(&tx, profile_id)?;
        if before.is_owner && before.active && !new_is_owner {
            ensure_not_last_owner(&tx, id)?;
        }
        let old_profile: String = tx.query_row(
            "SELECT name FROM profiles WHERE id = ?1",
            [before.profile_id],
            |r| r.get(0),
        )?;
        details.push_str(&format!(" ; profil « {old_profile} » → « {new_profile} »"));
    }
    tx.execute(
        "UPDATE users SET username = ?2, profile_id = ?3 WHERE id = ?1",
        rusqlite::params![id, username, profile_id],
    )?;
    activity::record(&tx, Some(actor.id), "user.updated", &details)?;
    tx.commit()?;
    Ok(())
}

pub fn set_active(
    conn: &mut Connection,
    session: Option<i64>,
    id: i64,
    active: bool,
) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::USERS_MANAGE)?;
    let user = fetch_row(conn, id)?;
    if user.active == active {
        return Ok(());
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !active && user.is_owner {
        ensure_not_last_owner(&tx, id)?;
    }
    tx.execute("UPDATE users SET active = ?2 WHERE id = ?1", rusqlite::params![id, active])?;
    activity::record(
        &tx,
        Some(actor.id),
        if active { "user.activated" } else { "user.deactivated" },
        &format!(
            "Compte « {} » {}",
            user.username,
            if active { "réactivé" } else { "désactivé" }
        ),
    )?;
    tx.commit()?;
    Ok(())
}

/// Remplace le mot de passe d'un compte et lève un éventuel verrouillage.
pub fn reset_password(
    conn: &mut Connection,
    session: Option<i64>,
    id: i64,
    new_password: &str,
) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::USERS_MANAGE)?;
    let user = fetch_row(conn, id)?;
    password::validate_password(new_password)?;
    let hash = password::hash_password(new_password)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE users SET password_hash = ?2, failed_attempts = 0, locked_until = NULL WHERE id = ?1",
        rusqlite::params![id, hash],
    )?;
    activity::record(
        &tx,
        Some(actor.id),
        "user.password_reset",
        &format!("Mot de passe du compte « {} » réinitialisé", user.username),
    )?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_users(state: State<'_, AppState>) -> AppResult<Vec<User>> {
    let conn = state.conn()?;
    list(&conn, state.session_user())
}

#[tauri::command]
pub fn create_user(
    state: State<'_, AppState>,
    username: String,
    password: String,
    profile_id: i64,
) -> AppResult<i64> {
    let mut conn = state.conn()?;
    create(&mut conn, state.session_user(), &username, &password, profile_id)
}

#[tauri::command]
pub fn update_user(
    state: State<'_, AppState>,
    id: i64,
    username: String,
    profile_id: i64,
) -> AppResult<()> {
    let mut conn = state.conn()?;
    update(&mut conn, state.session_user(), id, &username, profile_id)
}

#[tauri::command]
pub fn set_user_active(state: State<'_, AppState>, id: i64, active: bool) -> AppResult<()> {
    let mut conn = state.conn()?;
    set_active(&mut conn, state.session_user(), id, active)
}

#[tauri::command]
pub fn reset_user_password(
    state: State<'_, AppState>,
    id: i64,
    new_password: String,
) -> AppResult<()> {
    let mut conn = state.conn()?;
    reset_password(&mut conn, state.session_user(), id, &new_password)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::auth::{check_credentials, MAX_FAILED_ATTEMPTS};
    use crate::test_support::*;

    #[test]
    fn only_the_owner_can_manage_accounts_even_by_direct_call() {
        let mut t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        let owner_profile = t.profile_id("Propriétaire");
        let owner = t.owner;
        let session = Some(vendeur);

        // Un vendeur ne peut ni créer un compte, ni se promouvoir, ni toucher au propriétaire.
        assert!(matches!(
            create(&mut t.conn, session, "complice", "moto-secret-42", owner_profile),
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            update(&mut t.conn, session, vendeur, "vendeur1", owner_profile),
            Err(AppError::Forbidden(_))
        ));
        assert!(set_active(&mut t.conn, session, owner, false).is_err());
        assert!(reset_password(&mut t.conn, session, owner, "nouveau-secret-1").is_err());
        assert!(list(&t.conn, session).is_err());
        assert!(create(&mut t.conn, None, "complice", "moto-secret-42", owner_profile).is_err());

        assert_eq!(t.count("SELECT COUNT(*) FROM users"), 2);
        assert!(check_credentials(&t.conn, "patron", TEST_PASSWORD).is_ok());
    }

    #[test]
    fn owner_creates_an_account_that_can_log_in() {
        let mut t = TestDb::new();
        let profile = t.profile_id("Vendeur");
        let id = create(&mut t.conn, Some(t.owner), "  amine  ", "bougie-ngk-2026", profile).unwrap();

        let user = check_credentials(&t.conn, "amine", "bougie-ngk-2026").unwrap();
        assert_eq!(user.id, id);
        assert_eq!(user.profile_name, "Vendeur");
        assert!(!user.is_owner);

        let hash: String = t
            .conn
            .query_row("SELECT password_hash FROM users WHERE id = ?1", [id], |r| r.get(0))
            .unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'user.created'"), 1);
    }

    #[test]
    fn invalid_accounts_are_rejected() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let profile = t.profile_id("Vendeur");
        assert!(create(&mut t.conn, owner, "ab", "moto-secret-42", profile).is_err());
        assert!(create(&mut t.conn, owner, "amine", "court", profile).is_err());
        assert!(create(&mut t.conn, owner, "PATRON", "moto-secret-42", profile).is_err(), "identifiant pris");
        assert!(create(&mut t.conn, owner, "amine", "moto-secret-42", 999).is_err());

        t.conn.execute("UPDATE profiles SET active = 0 WHERE id = ?1", [profile]).unwrap();
        assert!(create(&mut t.conn, owner, "amine", "moto-secret-42", profile).is_err(), "profil désactivé");
        assert_eq!(t.count("SELECT COUNT(*) FROM users"), 1);
    }

    #[test]
    fn owner_changes_the_profile_of_another_account() {
        let mut t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        let magasinier = t.profile_id("Magasinier");
        update(&mut t.conn, Some(t.owner), vendeur, "karim", magasinier).unwrap();

        let user = session::load_user(&t.conn, vendeur).unwrap().unwrap();
        assert_eq!(user.username, "karim");
        assert_eq!(user.profile_name, "Magasinier");
        let details: String = t
            .conn
            .query_row("SELECT details FROM activity_log WHERE action = 'user.updated'", [], |r| r.get(0))
            .unwrap();
        assert!(details.contains("« Vendeur » → « Magasinier »"));
    }

    #[test]
    fn nobody_can_change_their_own_profile() {
        let mut t = TestDb::new();
        let owner = t.owner;
        let vendeur_profile = t.profile_id("Vendeur");
        assert!(matches!(
            update(&mut t.conn, Some(owner), owner, "patron", vendeur_profile),
            Err(AppError::Forbidden(_))
        ));
        // Changer seulement son identifiant reste permis.
        let owner_profile = t.profile_id("Propriétaire");
        update(&mut t.conn, Some(owner), owner, "le-patron", owner_profile).unwrap();
        assert!(session::load_user(&t.conn, owner).unwrap().unwrap().is_owner);
    }

    #[test]
    fn last_active_owner_cannot_be_deactivated() {
        let mut t = TestDb::new();
        let owner = t.owner;
        let refused = set_active(&mut t.conn, Some(owner), owner, false).unwrap_err();
        assert!(matches!(refused, AppError::Forbidden(_)));
        assert!(refused.to_string().contains("Propriétaire"));
        assert_eq!(t.count("SELECT active FROM users"), 1);

        // Avec un second propriétaire actif, le premier peut être désactivé…
        let second = t.add_user("associe", "Propriétaire");
        set_active(&mut t.conn, Some(second), owner, false).unwrap();
        // …mais le dernier restant ne peut plus l'être.
        assert!(set_active(&mut t.conn, Some(second), second, false).is_err());
        // Un propriétaire désactivé ne compte pas comme propriétaire actif.
        assert_eq!(
            t.count(
                "SELECT COUNT(*) FROM users u JOIN profiles p ON p.id = u.profile_id
                 WHERE p.is_system = 1 AND u.active = 1"
            ),
            1
        );
    }

    #[test]
    fn last_active_owner_cannot_be_demoted() {
        let mut t = TestDb::new();
        let vendeur_profile = t.profile_id("Vendeur");
        let tx = t.conn.transaction().unwrap();
        assert!(ensure_not_last_owner(&tx, t.owner).is_err());
        drop(tx);

        // Un propriétaire peut en rétrograder un autre, car il reste lui-même propriétaire.
        let second = t.add_user("associe", "Propriétaire");
        update(&mut t.conn, Some(t.owner), second, "associe", vendeur_profile).unwrap();
        assert!(!session::load_user(&t.conn, second).unwrap().unwrap().is_owner);
        let tx = t.conn.transaction().unwrap();
        assert!(ensure_not_last_owner(&tx, t.owner).is_err());
    }

    #[test]
    fn deactivated_account_can_be_reactivated() {
        let mut t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        set_active(&mut t.conn, Some(t.owner), vendeur, false).unwrap();
        assert!(check_credentials(&t.conn, "vendeur1", TEST_PASSWORD).is_err());
        set_active(&mut t.conn, Some(t.owner), vendeur, true).unwrap();
        assert!(check_credentials(&t.conn, "vendeur1", TEST_PASSWORD).is_ok());
    }

    #[test]
    fn password_reset_replaces_the_password_and_unlocks_the_account() {
        let mut t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        for _ in 0..MAX_FAILED_ATTEMPTS {
            let _ = check_credentials(&t.conn, "vendeur1", "mauvais-mot");
        }
        assert!(list(&t.conn, Some(t.owner)).unwrap().iter().any(|u| u.id == vendeur && u.locked));

        assert!(reset_password(&mut t.conn, Some(t.owner), vendeur, "court").is_err());
        reset_password(&mut t.conn, Some(t.owner), vendeur, "nouveau-secret-1").unwrap();

        assert!(check_credentials(&t.conn, "vendeur1", TEST_PASSWORD).is_err());
        assert!(check_credentials(&t.conn, "vendeur1", "nouveau-secret-1").is_ok());
        assert!(list(&t.conn, Some(t.owner)).unwrap().iter().all(|u| !u.locked));
    }
}
