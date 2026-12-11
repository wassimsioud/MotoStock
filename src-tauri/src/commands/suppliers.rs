//! Fournisseurs (section 4.2). Gestion réservée à `suppliers.manage` ; la liste
//! est aussi lisible avec `purchases.manage`, pour choisir le fournisseur d'un achat.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::auth::session::CurrentUser;
use crate::auth::{permissions, session};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierInput {
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Supplier {
    pub id: i64,
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub notes: Option<String>,
    pub active: bool,
    /// Nombre d'achats non annulés.
    pub purchase_count: i64,
}

fn clean(text: &Option<String>) -> Option<String> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

fn validate_name(name: &str) -> AppResult<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(AppError::Validation(
            "Le nom du fournisseur est obligatoire (120 caractères au plus).".into(),
        ));
    }
    Ok(name)
}

pub fn list(conn: &Connection, session: Option<i64>, include_inactive: bool) -> AppResult<Vec<Supplier>> {
    session::authorize_any(
        conn,
        session,
        &[permissions::SUPPLIERS_MANAGE, permissions::PURCHASES_MANAGE],
    )?;
    let mut stmt = conn.prepare(
        "SELECT s.id, s.name, s.phone, s.address, s.email, s.notes, s.active,
                (SELECT COUNT(*) FROM purchases p WHERE p.supplier_id = s.id AND p.status = 'valid')
         FROM suppliers s WHERE s.active = 1 OR ?1 ORDER BY s.name COLLATE NOCASE",
    )?;
    let suppliers = stmt
        .query_map([include_inactive], |r| {
            Ok(Supplier {
                id: r.get(0)?,
                name: r.get(1)?,
                phone: r.get(2)?,
                address: r.get(3)?,
                email: r.get(4)?,
                notes: r.get(5)?,
                active: r.get::<_, i64>(6)? != 0,
                purchase_count: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(suppliers)
}

pub fn create(conn: &Connection, session: Option<i64>, input: &SupplierInput) -> AppResult<i64> {
    session::authorize(conn, session, permissions::SUPPLIERS_MANAGE)?;
    let name = validate_name(&input.name)?;
    conn.execute(
        "INSERT INTO suppliers (name, phone, address, email, notes) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![name, clean(&input.phone), clean(&input.address), clean(&input.email), clean(&input.notes)],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn update(conn: &Connection, session: Option<i64>, id: i64, input: &SupplierInput) -> AppResult<()> {
    session::authorize(conn, session, permissions::SUPPLIERS_MANAGE)?;
    let name = validate_name(&input.name)?;
    let changed = conn.execute(
        "UPDATE suppliers SET name = ?2, phone = ?3, address = ?4, email = ?5, notes = ?6 WHERE id = ?1",
        rusqlite::params![id, name, clean(&input.phone), clean(&input.address), clean(&input.email), clean(&input.notes)],
    )?;
    if changed == 0 {
        return Err(AppError::Validation("Fournisseur introuvable.".into()));
    }
    Ok(())
}

/// Désactive ou réactive un fournisseur. Désactivé, il garde son historique
/// mais ne peut plus recevoir de nouvel achat.
pub fn set_active(conn: &Connection, session: Option<i64>, id: i64, active: bool) -> AppResult<()> {
    session::authorize(conn, session, permissions::SUPPLIERS_MANAGE)?;
    let changed = conn.execute(
        "UPDATE suppliers SET active = ?2 WHERE id = ?1",
        rusqlite::params![id, active],
    )?;
    if changed == 0 {
        return Err(AppError::Validation("Fournisseur introuvable.".into()));
    }
    Ok(())
}

/// Vrai si ce profil peut voir et choisir les fournisseurs.
pub(super) fn can_see(actor: &CurrentUser) -> bool {
    actor.has(permissions::SUPPLIERS_MANAGE) || actor.has(permissions::PURCHASES_MANAGE)
}

/// Fournisseur portant ce nom, créé s'il n'existe pas (`suppliers.manage`). Usage interne.
pub(super) fn find_or_create(conn: &Connection, actor: &CurrentUser, name: &str) -> AppResult<i64> {
    let name = validate_name(name)?;
    if !can_see(actor) {
        actor.require(permissions::SUPPLIERS_MANAGE)?;
    }
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM suppliers WHERE name = ?1 COLLATE NOCASE ORDER BY active DESC, id LIMIT 1",
            [name],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    actor.require(permissions::SUPPLIERS_MANAGE)?;
    conn.execute("INSERT INTO suppliers (name) VALUES (?1)", [name])?;
    Ok(conn.last_insert_rowid())
}

/// Nom d'un fournisseur actif, ou erreur. Usage interne.
pub(super) fn require_active(conn: &Connection, id: i64) -> AppResult<String> {
    let row: Option<(String, i64)> = conn
        .query_row("SELECT name, active FROM suppliers WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    match row {
        None => Err(AppError::Validation("Fournisseur introuvable.".into())),
        Some((name, 0)) => Err(AppError::Validation(format!("Le fournisseur « {name} » est désactivé."))),
        Some((name, _)) => Ok(name),
    }
}

#[tauri::command]
pub fn list_suppliers(state: State<'_, AppState>, include_inactive: bool) -> AppResult<Vec<Supplier>> {
    let conn = state.conn()?;
    list(&conn, state.session_user(), include_inactive)
}

#[tauri::command]
pub fn create_supplier(state: State<'_, AppState>, input: SupplierInput) -> AppResult<i64> {
    let conn = state.conn()?;
    create(&conn, state.session_user(), &input)
}

#[tauri::command]
pub fn update_supplier(state: State<'_, AppState>, id: i64, input: SupplierInput) -> AppResult<()> {
    let conn = state.conn()?;
    update(&conn, state.session_user(), id, &input)
}

#[tauri::command]
pub fn set_supplier_active(state: State<'_, AppState>, id: i64, active: bool) -> AppResult<()> {
    let conn = state.conn()?;
    set_active(&conn, state.session_user(), id, active)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    fn input(name: &str) -> SupplierInput {
        SupplierInput { name: name.into(), phone: Some(" 71 000 000 ".into()), notes: Some("  ".into()), ..Default::default() }
    }

    #[test]
    fn supplier_is_created_updated_and_deactivated() {
        let t = TestDb::new();
        let owner = Some(t.owner);
        let id = create(&t.conn, owner, &input("  Moto Pièces SARL ")).unwrap();
        let found = &list(&t.conn, owner, false).unwrap()[0];
        assert_eq!((found.name.as_str(), found.phone.as_deref(), found.notes.as_deref()), ("Moto Pièces SARL", Some("71 000 000"), None));

        update(&t.conn, owner, id, &SupplierInput { email: Some("contact@exemple.tn".into()), ..input("Moto Pièces") }).unwrap();
        assert_eq!(list(&t.conn, owner, false).unwrap()[0].email.as_deref(), Some("contact@exemple.tn"));

        set_active(&t.conn, owner, id, false).unwrap();
        assert!(list(&t.conn, owner, false).unwrap().is_empty());
        assert_eq!(list(&t.conn, owner, true).unwrap().len(), 1);
        assert!(require_active(&t.conn, id).is_err());

        assert!(create(&t.conn, owner, &input("  ")).is_err());
        assert!(update(&t.conn, owner, 999, &input("X")).is_err());
    }

    #[test]
    fn suppliers_respect_permissions() {
        let t = TestDb::new();
        let id = create(&t.conn, Some(t.owner), &input("Moto Pièces")).unwrap();
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));
        let magasinier = Some(t.add_user("magasinier1", "Magasinier"));

        assert!(matches!(list(&t.conn, vendeur, false), Err(AppError::Forbidden(_))));
        assert!(matches!(create(&t.conn, vendeur, &input("Pirate")), Err(AppError::Forbidden(_))));
        assert!(update(&t.conn, vendeur, id, &input("Pirate")).is_err());
        assert!(set_active(&t.conn, vendeur, id, false).is_err());
        assert!(list(&t.conn, None, false).is_err());

        assert!(create(&t.conn, magasinier, &input("Autre fournisseur")).is_ok());
        assert_eq!(list(&t.conn, magasinier, false).unwrap().len(), 2);
    }
}
