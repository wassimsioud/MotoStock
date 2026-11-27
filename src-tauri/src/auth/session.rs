//! Session et vérification des permissions.
//!
//! La session ne garde que l'identifiant de l'utilisateur connecté. À chaque
//! commande, l'utilisateur, son profil et ses permissions sont relus dans la
//! base : une modification de profil s'applique donc dès l'action suivante,
//! sans redémarrage (section 13.1).

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use super::permissions;
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentUser {
    pub id: i64,
    pub username: String,
    pub profile_id: i64,
    pub profile_name: String,
    /// Vrai pour le profil intégré Propriétaire.
    pub is_owner: bool,
    pub max_discount_percent: f64,
    pub permissions: Vec<String>,
}

impl CurrentUser {
    pub fn has(&self, permission: &str) -> bool {
        self.is_owner || self.permissions.iter().any(|p| p == permission)
    }

    pub fn require(&self, permission: &str) -> AppResult<()> {
        if self.has(permission) {
            return Ok(());
        }
        let label = permissions::find(permission).map_or(permission, |p| p.label);
        Err(AppError::Forbidden(format!(
            "Action refusée : votre profil « {} » n'a pas la permission « {label} ».",
            self.profile_name
        )))
    }
}

/// Charge un utilisateur avec ses permissions actuelles.
/// Renvoie `None` si le compte ou son profil est désactivé ou n'existe pas.
pub fn load_user(conn: &Connection, user_id: i64) -> AppResult<Option<CurrentUser>> {
    let row = conn
        .query_row(
            "SELECT u.id, u.username, p.id, p.name, p.is_system, p.max_discount_percent
             FROM users u JOIN profiles p ON p.id = u.profile_id
             WHERE u.id = ?1 AND u.active = 1 AND p.active = 1",
            [user_id],
            |r| {
                Ok(CurrentUser {
                    id: r.get(0)?,
                    username: r.get(1)?,
                    profile_id: r.get(2)?,
                    profile_name: r.get(3)?,
                    is_owner: r.get::<_, i64>(4)? != 0,
                    max_discount_percent: r.get(5)?,
                    permissions: Vec::new(),
                })
            },
        )
        .optional()?;

    let Some(mut user) = row else { return Ok(None) };

    user.permissions = if user.is_owner {
        // Le Propriétaire a toutes les permissions, par définition.
        permissions::ALL.iter().map(|p| p.code.to_string()).collect()
    } else {
        let mut stmt = conn.prepare(
            "SELECT permission FROM profile_permissions WHERE profile_id = ?1 ORDER BY permission",
        )?;
        let codes = stmt
            .query_map([user.profile_id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        // Une permission réservée au Propriétaire est ignorée même si elle
        // se trouvait par erreur dans la table.
        codes.into_iter().filter(|c| permissions::is_assignable(c)).collect()
    };
    Ok(Some(user))
}

/// Vérifie qu'une session valide existe.
pub fn authenticate(conn: &Connection, session: Option<i64>) -> AppResult<CurrentUser> {
    let not_logged_in = || AppError::Forbidden("Vous devez vous connecter.".into());
    let user_id = session.ok_or_else(not_logged_in)?;
    load_user(conn, user_id)?.ok_or_else(|| {
        AppError::Forbidden("Votre compte ou votre profil a été désactivé. Reconnectez-vous.".into())
    })
}

/// Vérifie la session et la permission demandée. À appeler au début de chaque commande.
pub fn authorize(conn: &Connection, session: Option<i64>, permission: &str) -> AppResult<CurrentUser> {
    let user = authenticate(conn, session)?;
    user.require(permission)?;
    Ok(user)
}

/// Comme `authorize`, mais une seule des permissions listées suffit.
pub fn authorize_any(
    conn: &Connection,
    session: Option<i64>,
    permissions: &[&str],
) -> AppResult<CurrentUser> {
    let user = authenticate(conn, session)?;
    if permissions.iter().any(|p| user.has(p)) {
        return Ok(user);
    }
    match permissions.first() {
        Some(first) => user.require(first).map(|_| user),
        None => Ok(user),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::permissions::*;
    use crate::test_support::*;

    /// Validation de l'étape 2 : un profil sans `parts.edit` est refusé par la
    /// vérification Rust elle-même, quel que soit ce qu'affiche l'interface.
    #[test]
    fn profile_without_parts_edit_is_refused() {
        let t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        let magasinier = t.add_user("magasinier1", "Magasinier");

        assert!(matches!(
            authorize(&t.conn, Some(vendeur), PARTS_EDIT),
            Err(AppError::Forbidden(_))
        ));
        assert!(authorize(&t.conn, Some(vendeur), PARTS_VIEW).is_ok());
        assert!(authorize(&t.conn, Some(magasinier), PARTS_EDIT).is_ok());
    }

    #[test]
    fn owner_has_every_permission() {
        let t = TestDb::new();
        for p in ALL {
            assert!(authorize(&t.conn, Some(t.owner), p.code).is_ok(), "{}", p.code);
        }
    }

    #[test]
    fn default_profiles_match_the_specification() {
        let t = TestDb::new();
        let vendeur = load_user(&t.conn, t.add_user("v", "Vendeur")).unwrap().unwrap();
        assert_eq!(vendeur.permissions, vec![PARTS_VIEW, SALES_CREATE, SALES_DISCOUNT]);
        assert_eq!(vendeur.max_discount_percent, 5.0);
        assert!(!vendeur.has(PRICES_PURCHASE_VIEW));
        assert!(!vendeur.has(REPORTS_FINANCIAL));
        assert!(!vendeur.has(SETTINGS_VAT));
    }

    #[test]
    fn no_session_is_refused() {
        let t = TestDb::new();
        assert!(matches!(
            authorize(&t.conn, None, PARTS_VIEW),
            Err(AppError::Forbidden(_))
        ));
        assert!(authorize(&t.conn, Some(9999), PARTS_VIEW).is_err());
    }

    #[test]
    fn deactivated_user_or_profile_loses_access_immediately() {
        let t = TestDb::new();
        let a = t.add_user("a", "Vendeur");
        let b = t.add_user("b", "Magasinier");

        t.conn.execute("UPDATE users SET active = 0 WHERE id = ?1", [a]).unwrap();
        assert!(authorize(&t.conn, Some(a), PARTS_VIEW).is_err());

        t.conn
            .execute("UPDATE profiles SET active = 0 WHERE name = 'Magasinier'", [])
            .unwrap();
        assert!(authorize(&t.conn, Some(b), PARTS_VIEW).is_err());
    }

    #[test]
    fn permission_changes_apply_to_the_next_action() {
        let t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        assert!(authorize(&t.conn, Some(vendeur), SALES_RETURN).is_err());

        t.conn
            .execute(
                "INSERT INTO profile_permissions (profile_id, permission)
                 SELECT id, 'sales.return' FROM profiles WHERE name = 'Vendeur'",
                [],
            )
            .unwrap();
        assert!(authorize(&t.conn, Some(vendeur), SALES_RETURN).is_ok());

        t.conn
            .execute("DELETE FROM profile_permissions WHERE permission = 'sales.return'", [])
            .unwrap();
        assert!(authorize(&t.conn, Some(vendeur), SALES_RETURN).is_err());
    }

    #[test]
    fn owner_only_permission_in_the_table_is_ignored() {
        let t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        t.conn
            .execute(
                "INSERT INTO profile_permissions (profile_id, permission)
                 SELECT id, 'users.manage' FROM profiles WHERE name = 'Vendeur'",
                [],
            )
            .unwrap();
        assert!(authorize(&t.conn, Some(vendeur), USERS_MANAGE).is_err());
    }

    #[test]
    fn authorize_any_accepts_one_matching_permission() {
        let t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        assert!(authorize_any(&t.conn, Some(vendeur), &[PARTS_EDIT, PARTS_VIEW]).is_ok());
        assert!(authorize_any(&t.conn, Some(vendeur), &[USERS_MANAGE, PROFILES_MANAGE]).is_err());
    }
}
