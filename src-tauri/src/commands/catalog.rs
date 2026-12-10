//! Catégories, marques et marques de moto (section 4.8) : trois listes de noms
//! gérées de la même façon.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::auth::{permissions, session};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const MAX_NAME_LENGTH: usize = 60;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Category,
    Brand,
    MotoBrand,
}

impl Kind {
    fn table(self) -> &'static str {
        match self {
            Kind::Category => "categories",
            Kind::Brand => "brands",
            Kind::MotoBrand => "moto_brands",
        }
    }

    fn part_column(self) -> &'static str {
        match self {
            Kind::Category => "category_id",
            Kind::Brand => "brand_id",
            Kind::MotoBrand => "moto_brand_id",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Kind::Category => "catégorie",
            Kind::Brand => "marque",
            Kind::MotoBrand => "marque de moto",
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub name: String,
    pub part_count: i64,
}

fn clean_name(name: &str) -> AppResult<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LENGTH {
        return Err(AppError::Validation(format!(
            "Le nom doit contenir entre 1 et {MAX_NAME_LENGTH} caractères."
        )));
    }
    Ok(name)
}

/// Renvoie l'identifiant du nom donné, en le créant s'il n'existe pas encore.
/// La casse est ignorée (« yamaha » retrouve « Yamaha »). Usage interne : la
/// permission est vérifiée par l'appelant.
pub fn find_or_create(conn: &Connection, kind: Kind, name: &str) -> AppResult<i64> {
    let name = clean_name(name)?;
    let table = kind.table();
    let existing: Option<i64> = conn
        .query_row(
            &format!("SELECT id FROM {table} WHERE name = ?1 COLLATE NOCASE"),
            [name],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    conn.execute(&format!("INSERT INTO {table} (name) VALUES (?1)"), [name])?;
    Ok(conn.last_insert_rowid())
}

pub fn list(conn: &Connection, session: Option<i64>, kind: Kind) -> AppResult<Vec<Entry>> {
    session::authorize(conn, session, permissions::PARTS_VIEW)?;
    let (table, column) = (kind.table(), kind.part_column());
    let mut stmt = conn.prepare(&format!(
        "SELECT t.id, t.name, (SELECT COUNT(*) FROM parts p WHERE p.{column} = t.id)
         FROM {table} t ORDER BY t.name COLLATE NOCASE"
    ))?;
    let entries = stmt
        .query_map([], |r| Ok(Entry { id: r.get(0)?, name: r.get(1)?, part_count: r.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(entries)
}

pub fn create(conn: &Connection, session: Option<i64>, kind: Kind, name: &str) -> AppResult<i64> {
    session::authorize(conn, session, permissions::PARTS_EDIT)?;
    find_or_create(conn, kind, name)
}

pub fn rename(conn: &mut Connection, session: Option<i64>, kind: Kind, id: i64, name: &str) -> AppResult<()> {
    session::authorize(conn, session, permissions::PARTS_EDIT)?;
    let name = clean_name(name)?;
    let table = kind.table();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let taken: bool = tx.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE name = ?1 COLLATE NOCASE AND id <> ?2)"),
        rusqlite::params![name, id],
        |r| r.get(0),
    )?;
    if taken {
        return Err(AppError::Validation(format!(
            "Une {} nommée « {name} » existe déjà.",
            kind.label()
        )));
    }
    let changed = tx.execute(
        &format!("UPDATE {table} SET name = ?2 WHERE id = ?1"),
        rusqlite::params![id, name],
    )?;
    if changed == 0 {
        return Err(AppError::Validation("Élément introuvable.".into()));
    }
    tx.commit()?;
    Ok(())
}

/// Supprime une catégorie ou une marque, seulement si aucune pièce ne l'utilise.
pub fn delete(conn: &mut Connection, session: Option<i64>, kind: Kind, id: i64) -> AppResult<()> {
    session::authorize(conn, session, permissions::PARTS_EDIT)?;
    let (table, column) = (kind.table(), kind.part_column());
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let used: i64 = tx.query_row(
        &format!("SELECT COUNT(*) FROM parts WHERE {column} = ?1"),
        [id],
        |r| r.get(0),
    )?;
    if used > 0 {
        return Err(AppError::Validation(format!(
            "Cette {} est utilisée par {used} pièce(s) : elle ne peut pas être supprimée.",
            kind.label()
        )));
    }
    tx.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id])?;
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn list_catalog_entries(state: State<'_, AppState>, kind: Kind) -> AppResult<Vec<Entry>> {
    let conn = state.conn()?;
    list(&conn, state.session_user(), kind)
}

#[tauri::command]
pub fn create_catalog_entry(state: State<'_, AppState>, kind: Kind, name: String) -> AppResult<i64> {
    let conn = state.conn()?;
    create(&conn, state.session_user(), kind, &name)
}

#[tauri::command]
pub fn rename_catalog_entry(state: State<'_, AppState>, kind: Kind, id: i64, name: String) -> AppResult<()> {
    let mut conn = state.conn()?;
    rename(&mut conn, state.session_user(), kind, id, &name)
}

#[tauri::command]
pub fn delete_catalog_entry(state: State<'_, AppState>, kind: Kind, id: i64) -> AppResult<()> {
    let mut conn = state.conn()?;
    delete(&mut conn, state.session_user(), kind, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn names_are_created_once_whatever_the_case() {
        let t = TestDb::new();
        let owner = Some(t.owner);
        let a = create(&t.conn, owner, Kind::Brand, "  Yamaha ").unwrap();
        let b = create(&t.conn, owner, Kind::Brand, "YAMAHA").unwrap();
        assert_eq!(a, b);
        assert_eq!(list(&t.conn, owner, Kind::Brand).unwrap().len(), 1);
        assert!(create(&t.conn, owner, Kind::Category, " ").is_err());
    }

    #[test]
    fn seller_can_read_but_not_change() {
        let mut t = TestDb::new();
        let id = create(&t.conn, Some(t.owner), Kind::Category, "Freinage").unwrap();
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));
        assert_eq!(list(&t.conn, vendeur, Kind::Category).unwrap().len(), 1);
        assert!(matches!(create(&t.conn, vendeur, Kind::Category, "Pirate"), Err(AppError::Forbidden(_))));
        assert!(rename(&mut t.conn, vendeur, Kind::Category, id, "Pirate").is_err());
        assert!(delete(&mut t.conn, vendeur, Kind::Category, id).is_err());
        assert!(list(&t.conn, None, Kind::Category).is_err());
    }

    #[test]
    fn rename_and_delete_follow_the_rules() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let brakes = create(&t.conn, owner, Kind::Category, "Freinage").unwrap();
        let engine = create(&t.conn, owner, Kind::Category, "Moteur").unwrap();
        assert!(rename(&mut t.conn, owner, Kind::Category, engine, "freinage").is_err());
        rename(&mut t.conn, owner, Kind::Category, engine, "Moteur et boîte").unwrap();

        let rate = t.add_rate("Normal", 19.0);
        t.conn
            .execute(
                "INSERT INTO parts (reference, name, vat_rate_id, category_id) VALUES ('R1', 'Plaquettes', ?1, ?2)",
                [rate, brakes],
            )
            .unwrap();
        assert!(delete(&mut t.conn, owner, Kind::Category, brakes).is_err());
        delete(&mut t.conn, owner, Kind::Category, engine).unwrap();

        let entries = list(&t.conn, owner, Kind::Category).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].part_count, 1);
    }
}
