//! Gestion des profils et de leurs permissions (section 13).
//!
//! Chaque fonction vérifie elle-même la session et la permission : les
//! commandes Tauri plus bas ne font que lui passer la session courante.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::activity;
use crate::auth::permissions::{self, PermissionDef};
use crate::auth::session;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const MIN_NAME_LENGTH: usize = 2;
const MAX_NAME_LENGTH: usize = 50;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInput {
    pub name: String,
    pub description: Option<String>,
    pub max_discount_percent: f64,
    pub permissions: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub is_system: bool,
    pub max_discount_percent: f64,
    pub active: bool,
    pub permissions: Vec<String>,
    pub user_count: i64,
    pub active_user_count: i64,
}

struct ProfileRow {
    name: String,
    is_system: bool,
    active: bool,
}

fn fetch_row(conn: &Connection, id: i64) -> AppResult<ProfileRow> {
    conn.query_row(
        "SELECT name, is_system, active FROM profiles WHERE id = ?1",
        [id],
        |r| {
            Ok(ProfileRow {
                name: r.get(0)?,
                is_system: r.get::<_, i64>(1)? != 0,
                active: r.get::<_, i64>(2)? != 0,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::Validation("Profil introuvable.".into()))
}

fn system_profile_is_locked() -> AppError {
    AppError::Forbidden(
        "Le profil Propriétaire est intégré : il ne peut être ni modifié, ni désactivé, ni supprimé.".into(),
    )
}

fn validate_name(conn: &Connection, name: &str, except_id: Option<i64>) -> AppResult<String> {
    let name = name.trim();
    let length = name.chars().count();
    if !(MIN_NAME_LENGTH..=MAX_NAME_LENGTH).contains(&length) {
        return Err(AppError::Validation(format!(
            "Le nom du profil doit contenir entre {MIN_NAME_LENGTH} et {MAX_NAME_LENGTH} caractères."
        )));
    }
    let taken: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM profiles WHERE name = ?1 COLLATE NOCASE AND id IS NOT ?2)",
        rusqlite::params![name, except_id],
        |r| r.get(0),
    )?;
    if taken {
        return Err(AppError::Validation(format!("Un profil nommé « {name} » existe déjà.")));
    }
    Ok(name.to_string())
}

fn validate_discount(value: f64) -> AppResult<f64> {
    if !value.is_finite() || !(0.0..=100.0).contains(&value) {
        return Err(AppError::Validation(
            "La remise maximale doit être comprise entre 0 et 100 %.".into(),
        ));
    }
    Ok(value)
}

/// Refuse les codes inconnus et les permissions réservées au Propriétaire.
fn validate_permissions(codes: &[String]) -> AppResult<Vec<String>> {
    let mut valid = Vec::new();
    for code in codes {
        match permissions::find(code) {
            None => {
                return Err(AppError::Validation(format!("Permission inconnue : « {code} ».")))
            }
            Some(def) if def.owner_only => {
                return Err(AppError::Forbidden(format!(
                    "La permission « {} » est réservée au profil Propriétaire.",
                    def.label
                )))
            }
            Some(_) => {
                if !valid.contains(code) {
                    valid.push(code.clone());
                }
            }
        }
    }
    valid.sort();
    Ok(valid)
}

fn clean_description(description: &Option<String>) -> Option<String> {
    description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_string)
}

fn permissions_of(conn: &Connection, profile_id: i64) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT permission FROM profile_permissions WHERE profile_id = ?1 ORDER BY permission",
    )?;
    let codes = stmt
        .query_map([profile_id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(codes.into_iter().filter(|c| permissions::is_assignable(c)).collect())
}

fn write_permissions(tx: &Transaction, profile_id: i64, codes: &[String]) -> AppResult<()> {
    tx.execute("DELETE FROM profile_permissions WHERE profile_id = ?1", [profile_id])?;
    for code in codes {
        tx.execute(
            "INSERT INTO profile_permissions (profile_id, permission) VALUES (?1, ?2)",
            rusqlite::params![profile_id, code],
        )?;
    }
    Ok(())
}

/// Déplace les utilisateurs d'un profil vers un autre. Renvoie le nombre de comptes déplacés.
fn reassign_users(tx: &Transaction, from: i64, to: i64, only_active: bool) -> AppResult<usize> {
    if from == to {
        return Err(AppError::Validation(
            "Choisissez un autre profil pour réaffecter les utilisateurs.".into(),
        ));
    }
    let target = fetch_row(tx, to)?;
    if !target.active {
        return Err(AppError::Validation(format!(
            "Le profil « {} » est désactivé : impossible d'y réaffecter des utilisateurs.",
            target.name
        )));
    }
    let sql = if only_active {
        "UPDATE users SET profile_id = ?2 WHERE profile_id = ?1 AND active = 1"
    } else {
        "UPDATE users SET profile_id = ?2 WHERE profile_id = ?1"
    };
    Ok(tx.execute(sql, [from, to])?)
}

/// Catalogue des permissions, pour l'écran de gestion des profils.
pub fn list_permissions(conn: &Connection, session: Option<i64>) -> AppResult<Vec<PermissionDef>> {
    session::authorize(conn, session, permissions::PROFILES_MANAGE)?;
    Ok(permissions::ALL.to_vec())
}

/// Liste des profils. Accessible aussi avec `users.manage`, pour choisir le profil d'un compte.
pub fn list(conn: &Connection, session: Option<i64>) -> AppResult<Vec<Profile>> {
    session::authorize_any(
        conn,
        session,
        &[permissions::PROFILES_MANAGE, permissions::USERS_MANAGE],
    )?;
    let mut stmt = conn.prepare(
        "SELECT p.id, p.name, p.description, p.is_system, p.max_discount_percent, p.active,
                (SELECT COUNT(*) FROM users u WHERE u.profile_id = p.id),
                (SELECT COUNT(*) FROM users u WHERE u.profile_id = p.id AND u.active = 1)
         FROM profiles p ORDER BY p.is_system DESC, p.name COLLATE NOCASE",
    )?;
    let mut profiles = stmt
        .query_map([], |r| {
            Ok(Profile {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                is_system: r.get::<_, i64>(3)? != 0,
                max_discount_percent: r.get(4)?,
                active: r.get::<_, i64>(5)? != 0,
                permissions: Vec::new(),
                user_count: r.get(6)?,
                active_user_count: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for profile in &mut profiles {
        profile.permissions = if profile.is_system {
            permissions::ALL.iter().map(|p| p.code.to_string()).collect()
        } else {
            permissions_of(conn, profile.id)?
        };
    }
    Ok(profiles)
}

pub fn create(conn: &mut Connection, session: Option<i64>, input: &ProfileInput) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::PROFILES_MANAGE)?;
    let name = validate_name(conn, &input.name, None)?;
    let discount = validate_discount(input.max_discount_percent)?;
    let codes = validate_permissions(&input.permissions)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO profiles (name, description, max_discount_percent) VALUES (?1, ?2, ?3)",
        rusqlite::params![name, clean_description(&input.description), discount],
    )?;
    let id = tx.last_insert_rowid();
    write_permissions(&tx, id, &codes)?;
    activity::record(
        &tx,
        Some(actor.id),
        "profile.created",
        &format!(
            "Profil « {name} » créé ; remise max {discount} % ; permissions : [{}]",
            codes.join(", ")
        ),
    )?;
    tx.commit()?;
    Ok(id)
}

pub fn update(
    conn: &mut Connection,
    session: Option<i64>,
    id: i64,
    input: &ProfileInput,
) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::PROFILES_MANAGE)?;
    let before = fetch_row(conn, id)?;
    if before.is_system {
        return Err(system_profile_is_locked());
    }
    if actor.profile_id == id {
        return Err(AppError::Forbidden(
            "Vous ne pouvez pas modifier votre propre profil.".into(),
        ));
    }
    let name = validate_name(conn, &input.name, Some(id))?;
    let discount = validate_discount(input.max_discount_percent)?;
    let codes = validate_permissions(&input.permissions)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let old_codes = permissions_of(&tx, id)?;
    let old_discount: f64 = tx.query_row(
        "SELECT max_discount_percent FROM profiles WHERE id = ?1",
        [id],
        |r| r.get(0),
    )?;
    tx.execute(
        "UPDATE profiles SET name = ?2, description = ?3, max_discount_percent = ?4 WHERE id = ?1",
        rusqlite::params![id, name, clean_description(&input.description), discount],
    )?;
    write_permissions(&tx, id, &codes)?;
    activity::record(
        &tx,
        Some(actor.id),
        "profile.updated",
        &format!(
            "Profil « {} » modifié (nom : « {name} ») ; remise max {old_discount} % → {discount} % ; \
             permissions : [{}] → [{}]",
            before.name,
            old_codes.join(", "),
            codes.join(", ")
        ),
    )?;
    tx.commit()?;
    Ok(())
}

/// Crée un nouveau profil avec les mêmes permissions et la même remise qu'un profil existant.
/// Les permissions réservées au Propriétaire ne sont jamais copiées.
pub fn duplicate(
    conn: &mut Connection,
    session: Option<i64>,
    id: i64,
    new_name: &str,
) -> AppResult<i64> {
    session::authorize(conn, session, permissions::PROFILES_MANAGE)?;
    let source = fetch_row(conn, id)?;
    let (description, discount): (Option<String>, f64) = conn.query_row(
        "SELECT description, max_discount_percent FROM profiles WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let codes = if source.is_system {
        permissions::ALL
            .iter()
            .filter(|p| !p.owner_only)
            .map(|p| p.code.to_string())
            .collect()
    } else {
        permissions_of(conn, id)?
    };
    create(
        conn,
        session,
        &ProfileInput {
            name: new_name.to_string(),
            description: if source.is_system { None } else { description },
            max_discount_percent: discount,
            permissions: codes,
        },
    )
}

/// Active ou désactive un profil. Un profil qui a encore des utilisateurs actifs
/// ne peut être désactivé qu'en les réaffectant à un autre profil.
pub fn set_active(
    conn: &mut Connection,
    session: Option<i64>,
    id: i64,
    active: bool,
    reassign_to: Option<i64>,
) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::PROFILES_MANAGE)?;
    let profile = fetch_row(conn, id)?;
    if profile.is_system {
        return Err(system_profile_is_locked());
    }
    if profile.active == active {
        return Ok(());
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut moved = 0;
    if !active {
        let active_users: i64 = tx.query_row(
            "SELECT COUNT(*) FROM users WHERE profile_id = ?1 AND active = 1",
            [id],
            |r| r.get(0),
        )?;
        if active_users > 0 {
            let Some(target) = reassign_to else {
                return Err(AppError::Validation(format!(
                    "Le profil « {} » a encore {active_users} utilisateur(s) actif(s). \
                     Choisissez le profil auquel les réaffecter.",
                    profile.name
                )));
            };
            moved = reassign_users(&tx, id, target, true)?;
        }
    }
    tx.execute("UPDATE profiles SET active = ?2 WHERE id = ?1", rusqlite::params![id, active])?;
    activity::record(
        &tx,
        Some(actor.id),
        if active { "profile.activated" } else { "profile.deactivated" },
        &format!(
            "Profil « {} » {} ; {moved} utilisateur(s) réaffecté(s)",
            profile.name,
            if active { "réactivé" } else { "désactivé" }
        ),
    )?;
    tx.commit()?;
    Ok(())
}

/// Supprime un profil. S'il a encore des comptes (actifs ou non), ils doivent
/// être réaffectés à un autre profil.
pub fn delete(
    conn: &mut Connection,
    session: Option<i64>,
    id: i64,
    reassign_to: Option<i64>,
) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::PROFILES_MANAGE)?;
    let profile = fetch_row(conn, id)?;
    if profile.is_system {
        return Err(system_profile_is_locked());
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let users: i64 =
        tx.query_row("SELECT COUNT(*) FROM users WHERE profile_id = ?1", [id], |r| r.get(0))?;
    let mut moved = 0;
    if users > 0 {
        let Some(target) = reassign_to else {
            return Err(AppError::Validation(format!(
                "Le profil « {} » a encore {users} utilisateur(s). \
                 Choisissez le profil auquel les réaffecter avant la suppression.",
                profile.name
            )));
        };
        moved = reassign_users(&tx, id, target, false)?;
    }
    tx.execute("DELETE FROM profiles WHERE id = ?1", [id])?;
    activity::record(
        &tx,
        Some(actor.id),
        "profile.deleted",
        &format!("Profil « {} » supprimé ; {moved} utilisateur(s) réaffecté(s)", profile.name),
    )?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_permissions_catalog(state: State<'_, AppState>) -> AppResult<Vec<PermissionDef>> {
    let conn = state.conn()?;
    list_permissions(&conn, state.session_user())
}

#[tauri::command]
pub fn list_profiles(state: State<'_, AppState>) -> AppResult<Vec<Profile>> {
    let conn = state.conn()?;
    list(&conn, state.session_user())
}

#[tauri::command]
pub fn create_profile(state: State<'_, AppState>, input: ProfileInput) -> AppResult<i64> {
    let mut conn = state.conn()?;
    create(&mut conn, state.session_user(), &input)
}

#[tauri::command]
pub fn update_profile(state: State<'_, AppState>, id: i64, input: ProfileInput) -> AppResult<()> {
    let mut conn = state.conn()?;
    update(&mut conn, state.session_user(), id, &input)
}

#[tauri::command]
pub fn duplicate_profile(state: State<'_, AppState>, id: i64, new_name: String) -> AppResult<i64> {
    let mut conn = state.conn()?;
    duplicate(&mut conn, state.session_user(), id, &new_name)
}

#[tauri::command]
pub fn set_profile_active(
    state: State<'_, AppState>,
    id: i64,
    active: bool,
    reassign_to: Option<i64>,
) -> AppResult<()> {
    let mut conn = state.conn()?;
    set_active(&mut conn, state.session_user(), id, active, reassign_to)
}

#[tauri::command]
pub fn delete_profile(
    state: State<'_, AppState>,
    id: i64,
    reassign_to: Option<i64>,
) -> AppResult<()> {
    let mut conn = state.conn()?;
    delete(&mut conn, state.session_user(), id, reassign_to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    fn input(name: &str, permissions: &[&str]) -> ProfileInput {
        ProfileInput {
            name: name.into(),
            description: Some("  Profil de test  ".into()),
            max_discount_percent: 10.0,
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
        }
    }

    fn find(t: &TestDb, name: &str) -> Profile {
        list(&t.conn, Some(t.owner))
            .unwrap()
            .into_iter()
            .find(|p| p.name == name)
            .unwrap()
    }

    #[test]
    fn only_the_owner_can_manage_profiles_even_by_direct_call() {
        let mut t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        let magasinier_profile = t.profile_id("Magasinier");
        let session = Some(vendeur);

        assert!(matches!(create(&mut t.conn, session, &input("Pirate", &[])), Err(AppError::Forbidden(_))));
        assert!(matches!(
            update(&mut t.conn, session, magasinier_profile, &input("Pirate", &["parts.edit"])),
            Err(AppError::Forbidden(_))
        ));
        assert!(duplicate(&mut t.conn, session, magasinier_profile, "Copie").is_err());
        assert!(set_active(&mut t.conn, session, magasinier_profile, false, None).is_err());
        assert!(delete(&mut t.conn, session, magasinier_profile, None).is_err());
        assert!(list(&t.conn, session).is_err());
        assert!(list_permissions(&t.conn, session).is_err());
        // Sans session du tout : refus également.
        assert!(create(&mut t.conn, None, &input("Pirate", &[])).is_err());

        assert_eq!(t.count("SELECT COUNT(*) FROM profiles"), 3);
    }

    #[test]
    fn owner_creates_a_profile_with_chosen_permissions() {
        let mut t = TestDb::new();
        let id = create(
            &mut t.conn,
            Some(t.owner),
            &input("  Caissier  ", &["sales.create", "parts.view", "sales.create"]),
        )
        .unwrap();

        let profile = find(&t, "Caissier");
        assert_eq!(profile.id, id);
        assert_eq!(profile.description.as_deref(), Some("Profil de test"));
        assert_eq!(profile.permissions, vec!["parts.view", "sales.create"]);
        assert_eq!(profile.max_discount_percent, 10.0);
        assert!(profile.active && !profile.is_system);
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'profile.created'"), 1);
    }

    #[test]
    fn invalid_profiles_are_rejected() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        assert!(create(&mut t.conn, owner, &input("x", &[])).is_err());
        assert!(create(&mut t.conn, owner, &input("vendeur", &[])).is_err(), "nom déjà pris");
        assert!(create(&mut t.conn, owner, &input("Test", &["nimporte.quoi"])).is_err());
        let mut bad_discount = input("Test", &[]);
        bad_discount.max_discount_percent = 150.0;
        assert!(create(&mut t.conn, owner, &bad_discount).is_err());
        assert_eq!(t.count("SELECT COUNT(*) FROM profiles"), 3);
    }

    #[test]
    fn owner_only_permissions_cannot_be_given_to_another_profile() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        for code in ["users.manage", "profiles.manage"] {
            assert!(matches!(
                create(&mut t.conn, owner, &input("Adjoint", &[code])),
                Err(AppError::Forbidden(_))
            ));
        }
        // settings.vat, elle, peut être déléguée.
        assert!(create(&mut t.conn, owner, &input("Adjoint", &["settings.vat"])).is_ok());
    }

    #[test]
    fn updating_a_profile_changes_what_its_users_can_do() {
        let mut t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        let profile = t.profile_id("Vendeur");
        assert!(session::authorize(&t.conn, Some(vendeur), "parts.edit").is_err());

        update(&mut t.conn, Some(t.owner), profile, &input("Vendeur confirmé", &["parts.view", "parts.edit"]))
            .unwrap();

        assert!(session::authorize(&t.conn, Some(vendeur), "parts.edit").is_ok());
        assert!(session::authorize(&t.conn, Some(vendeur), "sales.create").is_err());
        let updated = find(&t, "Vendeur confirmé");
        assert_eq!(updated.max_discount_percent, 10.0);

        let details: String = t
            .conn
            .query_row(
                "SELECT details FROM activity_log WHERE action = 'profile.updated'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(details.contains("5 % → 10 %"));
        assert!(details.contains("sales.discount"));
    }

    #[test]
    fn system_profile_cannot_be_modified_deactivated_or_deleted() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let system = t.profile_id("Propriétaire");

        assert!(matches!(update(&mut t.conn, owner, system, &input("Chef", &[])), Err(AppError::Forbidden(_))));
        assert!(matches!(set_active(&mut t.conn, owner, system, false, None), Err(AppError::Forbidden(_))));
        assert!(matches!(delete(&mut t.conn, owner, system, None), Err(AppError::Forbidden(_))));

        let profile = find(&t, "Propriétaire");
        assert!(profile.active && profile.is_system);
        assert_eq!(profile.permissions.len(), permissions::ALL.len());
    }

    #[test]
    fn duplicate_copies_permissions_and_discount() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let (vendeur_profile, system) = (t.profile_id("Vendeur"), t.profile_id("Propriétaire"));
        duplicate(&mut t.conn, owner, vendeur_profile, "Vendeur junior").unwrap();
        let copy = find(&t, "Vendeur junior");
        assert_eq!(copy.permissions, find(&t, "Vendeur").permissions);
        assert_eq!(copy.max_discount_percent, 5.0);

        // Copier le Propriétaire ne transmet jamais les permissions réservées.
        duplicate(&mut t.conn, owner, system, "Gérant").unwrap();
        let manager = find(&t, "Gérant");
        assert!(!manager.is_system);
        assert_eq!(manager.permissions.len(), permissions::ALL.len() - 2);
        assert!(!manager.permissions.iter().any(|p| p == "users.manage" || p == "profiles.manage"));

        assert!(duplicate(&mut t.conn, owner, vendeur_profile, "Vendeur").is_err());
    }

    #[test]
    fn profile_with_active_users_needs_reassignment_before_deactivation() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let vendeur = t.add_user("vendeur1", "Vendeur");
        let (vendeur_profile, magasinier_profile) = (t.profile_id("Vendeur"), t.profile_id("Magasinier"));

        let refused = set_active(&mut t.conn, owner, vendeur_profile, false, None).unwrap_err();
        assert!(refused.to_string().contains("réaffecter"));
        assert!(find(&t, "Vendeur").active);

        assert!(set_active(&mut t.conn, owner, vendeur_profile, false, Some(vendeur_profile)).is_err());

        set_active(&mut t.conn, owner, vendeur_profile, false, Some(magasinier_profile)).unwrap();
        assert!(!find(&t, "Vendeur").active);
        let user = session::load_user(&t.conn, vendeur).unwrap().unwrap();
        assert_eq!(user.profile_name, "Magasinier");

        // Réactivation simple.
        set_active(&mut t.conn, owner, vendeur_profile, true, None).unwrap();
        assert!(find(&t, "Vendeur").active);
    }

    #[test]
    fn unused_profile_is_deleted_and_used_profile_needs_reassignment() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let vendeur = t.add_user("vendeur1", "Vendeur");
        let (vendeur_profile, magasinier_profile) = (t.profile_id("Vendeur"), t.profile_id("Magasinier"));

        // Magasinier n'a aucun compte : suppression directe.
        delete(&mut t.conn, owner, magasinier_profile, None).unwrap();
        assert_eq!(t.count("SELECT COUNT(*) FROM profiles WHERE name = 'Magasinier'"), 0);
        assert_eq!(t.count("SELECT COUNT(*) FROM profile_permissions WHERE profile_id = 3"), 0);

        // Vendeur a un compte : refus sans réaffectation.
        assert!(delete(&mut t.conn, owner, vendeur_profile, None).is_err());
        assert_eq!(t.count("SELECT COUNT(*) FROM profiles WHERE name = 'Vendeur'"), 1);

        let caissier = create(&mut t.conn, owner, &input("Caissier", &["parts.view"])).unwrap();
        delete(&mut t.conn, owner, vendeur_profile, Some(caissier)).unwrap();
        assert_eq!(t.count("SELECT COUNT(*) FROM profiles WHERE name = 'Vendeur'"), 0);
        assert_eq!(session::load_user(&t.conn, vendeur).unwrap().unwrap().profile_id, caissier);
    }

    #[test]
    fn users_cannot_be_reassigned_to_a_deactivated_profile() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        t.add_user("vendeur1", "Vendeur");
        let (vendeur_profile, magasinier_profile) = (t.profile_id("Vendeur"), t.profile_id("Magasinier"));
        set_active(&mut t.conn, owner, magasinier_profile, false, None).unwrap();
        assert!(delete(&mut t.conn, owner, vendeur_profile, Some(magasinier_profile)).is_err());
        assert_eq!(t.count("SELECT COUNT(*) FROM profiles WHERE name = 'Vendeur'"), 1);
    }
}
