//! Achats auprès des fournisseurs (section 4.3).
//!
//! Un achat est enregistré dans une transaction unique : bon d'achat, lignes,
//! augmentation du stock et un mouvement de stock par ligne. Les prix d'achat
//! sont hors taxes.
//!
//! Permissions : `purchases.manage` pour créer et consulter ; l'annulation est
//! réservée au profil Propriétaire et laisse une trace.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::{activity, suppliers};
use crate::auth::{permissions, session};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const PAGE_SIZE: i64 = 50;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseItemInput {
    pub part_id: i64,
    pub quantity: i64,
    /// Prix d'achat unitaire hors taxes, en plus petite unité de la devise.
    pub unit_purchase_price: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseInput {
    pub supplier_id: i64,
    /// Date du bon d'achat (`AAAA-MM-JJ`). Aujourd'hui si absente.
    pub date: Option<String>,
    pub items: Vec<PurchaseItemInput>,
    /// Remplacer le prix d'achat des pièces par celui de cet achat.
    #[serde(default)]
    pub update_part_prices: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Purchase {
    pub id: i64,
    pub supplier_id: i64,
    pub supplier_name: String,
    pub date: String,
    pub total: i64,
    /// `valid` ou `cancelled`.
    pub status: String,
    pub username: String,
    pub item_count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseItem {
    pub part_id: i64,
    pub reference: String,
    pub name: String,
    pub quantity: i64,
    pub unit_purchase_price: i64,
    pub line_total: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseDetail {
    #[serde(flatten)]
    pub purchase: Purchase,
    pub items: Vec<PurchaseItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchasePage {
    pub items: Vec<Purchase>,
    pub total: i64,
}

const SELECT_PURCHASE: &str = "SELECT p.id, p.supplier_id, s.name, p.date, p.total, p.status, u.username,
        (SELECT COUNT(*) FROM purchase_items i WHERE i.purchase_id = p.id)
 FROM purchases p JOIN suppliers s ON s.id = p.supplier_id JOIN users u ON u.id = p.user_id";

fn map_purchase(row: &rusqlite::Row) -> rusqlite::Result<Purchase> {
    Ok(Purchase {
        id: row.get(0)?,
        supplier_id: row.get(1)?,
        supplier_name: row.get(2)?,
        date: row.get(3)?,
        total: row.get(4)?,
        status: row.get(5)?,
        username: row.get(6)?,
        item_count: row.get(7)?,
    })
}

/// Transforme une date `AAAA-MM-JJ` en date ISO 8601, ou renvoie l'instant présent.
fn resolve_date(conn: &Connection, date: &Option<String>) -> AppResult<String> {
    match date.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        None => Ok(conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))?),
        Some(day) => {
            let valid: bool = conn.query_row(
                "SELECT date(?1) IS NOT NULL AND date(?1) = ?1 AND ?1 <= date('now', '+1 day')",
                [day],
                |r| r.get(0),
            )?;
            if !valid {
                return Err(AppError::Validation(format!(
                    "Date d'achat invalide ou dans le futur : « {day} »."
                )));
            }
            Ok(format!("{day}T00:00:00Z"))
        }
    }
}

/// Enregistre un achat et augmente le stock. Renvoie l'identifiant de l'achat.
pub fn create(conn: &mut Connection, session: Option<i64>, input: &PurchaseInput) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::PURCHASES_MANAGE)?;
    if input.items.is_empty() {
        return Err(AppError::Validation("Ajoutez au moins une pièce à l'achat.".into()));
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    suppliers::require_active(&tx, input.supplier_id)?;
    let date = resolve_date(&tx, &input.date)?;

    tx.execute(
        "INSERT INTO purchases (supplier_id, date, total, user_id) VALUES (?1, ?2, 0, ?3)",
        rusqlite::params![input.supplier_id, date, actor.id],
    )?;
    let purchase_id = tx.last_insert_rowid();

    let mut total: i64 = 0;
    for item in &input.items {
        let part: Option<(String, i64, i64)> = tx
            .query_row(
                "SELECT reference, active, purchase_price FROM parts WHERE id = ?1",
                [item.part_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((reference, active, old_price)) = part else {
            return Err(AppError::Validation("Une pièce de l'achat est introuvable.".into()));
        };
        if active == 0 {
            return Err(AppError::Validation(format!("La pièce « {reference} » est désactivée.")));
        }
        if item.quantity <= 0 {
            return Err(AppError::Validation(format!(
                "Pièce « {reference} » : la quantité doit être supérieure à zéro."
            )));
        }
        if item.unit_purchase_price < 0 {
            return Err(AppError::Validation(format!(
                "Pièce « {reference} » : le prix d'achat ne peut pas être négatif."
            )));
        }
        let line_total = item
            .quantity
            .checked_mul(item.unit_purchase_price)
            .and_then(|line| total.checked_add(line).map(|sum| (line, sum)))
            .ok_or_else(|| AppError::Validation("Montant de l'achat trop grand.".into()))?;
        total = line_total.1;

        tx.execute(
            "INSERT INTO purchase_items (purchase_id, part_id, quantity, unit_purchase_price)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![purchase_id, item.part_id, item.quantity, item.unit_purchase_price],
        )?;
        tx.execute(
            "UPDATE parts SET quantity = quantity + ?2, supplier_id = ?3 WHERE id = ?1",
            [item.part_id, item.quantity, input.supplier_id],
        )?;
        tx.execute(
            "INSERT INTO stock_movements (part_id, type, quantity, date, reason, ref_id, user_id)
             VALUES (?1, 'purchase', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4, ?5)",
            rusqlite::params![item.part_id, item.quantity, format!("Achat n° {purchase_id}"), purchase_id, actor.id],
        )?;
        if input.update_part_prices && old_price != item.unit_purchase_price {
            tx.execute(
                "UPDATE parts SET purchase_price = ?2 WHERE id = ?1",
                [item.part_id, item.unit_purchase_price],
            )?;
            activity::record(
                &tx,
                Some(actor.id),
                "part.price_changed",
                &format!(
                    "Pièce « {reference} » : prix d'achat {old_price} → {} (achat n° {purchase_id})",
                    item.unit_purchase_price
                ),
            )?;
        }
    }
    tx.execute("UPDATE purchases SET total = ?2 WHERE id = ?1", [purchase_id, total])?;
    tx.commit()?;
    Ok(purchase_id)
}

/// Historique des achats, du plus récent au plus ancien, éventuellement pour un seul fournisseur.
pub fn list(
    conn: &Connection,
    session: Option<i64>,
    supplier_id: Option<i64>,
    page: Option<i64>,
) -> AppResult<PurchasePage> {
    session::authorize_any(
        conn,
        session,
        &[permissions::PURCHASES_MANAGE, permissions::SUPPLIERS_MANAGE],
    )?;
    let total: i64 = conn.query_row(
        "SELECT COUNT(*) FROM purchases WHERE ?1 IS NULL OR supplier_id = ?1",
        [supplier_id],
        |r| r.get(0),
    )?;
    let offset = (page.unwrap_or(1).max(1) - 1) * PAGE_SIZE;
    let mut stmt = conn.prepare(&format!(
        "{SELECT_PURCHASE} WHERE ?1 IS NULL OR p.supplier_id = ?1 ORDER BY p.date DESC, p.id DESC LIMIT ?2 OFFSET ?3"
    ))?;
    let items = stmt
        .query_map(rusqlite::params![supplier_id, PAGE_SIZE, offset], map_purchase)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PurchasePage { items, total })
}

pub fn get(conn: &Connection, session: Option<i64>, id: i64) -> AppResult<PurchaseDetail> {
    session::authorize_any(
        conn,
        session,
        &[permissions::PURCHASES_MANAGE, permissions::SUPPLIERS_MANAGE],
    )?;
    let purchase = conn
        .query_row(&format!("{SELECT_PURCHASE} WHERE p.id = ?1"), [id], map_purchase)
        .optional()?
        .ok_or_else(|| AppError::Validation("Achat introuvable.".into()))?;
    let mut stmt = conn.prepare(
        "SELECT i.part_id, p.reference, p.name, i.quantity, i.unit_purchase_price
         FROM purchase_items i JOIN parts p ON p.id = i.part_id WHERE i.purchase_id = ?1 ORDER BY i.id",
    )?;
    let items = stmt
        .query_map([id], |r| {
            let (quantity, price): (i64, i64) = (r.get(3)?, r.get(4)?);
            Ok(PurchaseItem {
                part_id: r.get(0)?,
                reference: r.get(1)?,
                name: r.get(2)?,
                quantity,
                unit_purchase_price: price,
                line_total: quantity * price,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PurchaseDetail { purchase, items })
}

/// Annule un achat : réservé au Propriétaire, tracé dans le journal. Le stock
/// reçu est retiré ; l'annulation est refusée si une partie a déjà été vendue.
pub fn cancel(conn: &mut Connection, session: Option<i64>, id: i64) -> AppResult<()> {
    let actor = session::authenticate(conn, session)?;
    if !actor.is_owner {
        return Err(AppError::Forbidden(
            "L'annulation d'un achat est réservée au Propriétaire.".into(),
        ));
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, i64, String)> = tx
        .query_row(
            "SELECT p.status, p.total, s.name FROM purchases p JOIN suppliers s ON s.id = p.supplier_id WHERE p.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((status, total, supplier)) = row else {
        return Err(AppError::Validation("Achat introuvable.".into()));
    };
    if status != "valid" {
        return Err(AppError::Validation("Cet achat est déjà annulé.".into()));
    }

    let items: Vec<(i64, i64, String, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT i.part_id, SUM(i.quantity), p.reference, p.quantity
             FROM purchase_items i JOIN parts p ON p.id = i.part_id
             WHERE i.purchase_id = ?1 GROUP BY i.part_id",
        )?;
        let rows = stmt
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        rows
    };
    for (part_id, quantity, reference, in_stock) in &items {
        if in_stock < quantity {
            return Err(AppError::Validation(format!(
                "Annulation impossible : il ne reste que {in_stock} « {reference} » en stock \
                 sur les {quantity} reçus. Le stock ne peut pas devenir négatif."
            )));
        }
        tx.execute("UPDATE parts SET quantity = quantity - ?2 WHERE id = ?1", [part_id, quantity])?;
        tx.execute(
            "INSERT INTO stock_movements (part_id, type, quantity, date, reason, ref_id, user_id)
             VALUES (?1, 'purchase', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4, ?5)",
            rusqlite::params![part_id, -quantity, format!("Annulation de l'achat n° {id}"), id, actor.id],
        )?;
    }
    tx.execute("UPDATE purchases SET status = 'cancelled' WHERE id = ?1", [id])?;
    activity::record(
        &tx,
        Some(actor.id),
        "purchase.cancelled",
        &format!("Achat n° {id} annulé (fournisseur « {supplier} », total {total} en plus petite unité)"),
    )?;
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn create_purchase(state: State<'_, AppState>, input: PurchaseInput) -> AppResult<i64> {
    let mut conn = state.conn()?;
    create(&mut conn, state.session_user(), &input)
}

#[tauri::command]
pub fn list_purchases(
    state: State<'_, AppState>,
    supplier_id: Option<i64>,
    page: Option<i64>,
) -> AppResult<PurchasePage> {
    let conn = state.conn()?;
    list(&conn, state.session_user(), supplier_id, page)
}

#[tauri::command]
pub fn get_purchase(state: State<'_, AppState>, id: i64) -> AppResult<PurchaseDetail> {
    let conn = state.conn()?;
    get(&conn, state.session_user(), id)
}

#[tauri::command]
pub fn cancel_purchase(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let mut conn = state.conn()?;
    cancel(&mut conn, state.session_user(), id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::suppliers::SupplierInput;
    use crate::test_support::*;

    struct Fixture {
        t: TestDb,
        supplier: i64,
        plugs: i64,
        pads: i64,
    }

    fn fixture() -> Fixture {
        let t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let plugs = t.add_part("BG", "Bougie", rate, 5, 9_000, 4_000);
        let pads = t.add_part("PL", "Plaquettes", rate, 0, 32_000, 18_000);
        let supplier = suppliers::create(
            &t.conn,
            Some(t.owner),
            &SupplierInput { name: "Moto Pièces".into(), ..Default::default() },
        )
        .unwrap();
        Fixture { t, supplier, plugs, pads }
    }

    fn item(part_id: i64, quantity: i64, price: i64) -> PurchaseItemInput {
        PurchaseItemInput { part_id, quantity, unit_purchase_price: price }
    }

    fn stock(t: &TestDb, part: i64) -> i64 {
        t.conn.query_row("SELECT quantity FROM parts WHERE id = ?1", [part], |r| r.get(0)).unwrap()
    }

    /// Validation de l'étape 5 : un achat validé augmente le stock et crée un mouvement.
    #[test]
    fn purchase_increases_stock_and_records_movements() {
        let mut f = fixture();
        let id = create(
            &mut f.t.conn,
            Some(f.t.owner),
            &PurchaseInput {
                supplier_id: f.supplier,
                date: Some("2026-11-20".into()),
                items: vec![item(f.plugs, 20, 4_500), item(f.pads, 6, 18_000)],
                update_part_prices: false,
            },
        )
        .unwrap();

        assert_eq!(stock(&f.t, f.plugs), 25);
        assert_eq!(stock(&f.t, f.pads), 6);

        let detail = get(&f.t.conn, Some(f.t.owner), id).unwrap();
        assert_eq!(detail.purchase.total, 20 * 4_500 + 6 * 18_000);
        assert_eq!(detail.purchase.date, "2026-11-20T00:00:00Z");
        assert_eq!(detail.purchase.status, "valid");
        assert_eq!(detail.items.len(), 2);
        assert_eq!(detail.items[0].line_total, 90_000);

        let movements: Vec<(i64, String, i64, i64)> = f
            .t
            .conn
            .prepare("SELECT part_id, type, quantity, ref_id FROM stock_movements ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(movements, vec![(f.plugs, "purchase".to_string(), 20, id), (f.pads, "purchase".to_string(), 6, id)]);

        // Sans l'option, le prix d'achat des pièces ne change pas.
        assert_eq!(f.t.count("SELECT purchase_price FROM parts WHERE reference = 'BG'"), 4_000);
    }

    #[test]
    fn part_purchase_price_is_updated_only_on_request() {
        let mut f = fixture();
        create(
            &mut f.t.conn,
            Some(f.t.owner),
            &PurchaseInput { supplier_id: f.supplier, date: None, items: vec![item(f.plugs, 1, 4_500)], update_part_prices: true },
        )
        .unwrap();
        assert_eq!(f.t.count("SELECT purchase_price FROM parts WHERE reference = 'BG'"), 4_500);
        let details: String = f
            .t
            .conn
            .query_row("SELECT details FROM activity_log WHERE action = 'part.price_changed'", [], |r| r.get(0))
            .unwrap();
        assert!(details.contains("4000 → 4500"));
    }

    #[test]
    fn invalid_purchase_saves_nothing_at_all() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let attempt = |f: &mut Fixture, items: Vec<PurchaseItemInput>, supplier: i64, date: Option<&str>| {
            create(
                &mut f.t.conn,
                owner,
                &PurchaseInput { supplier_id: supplier, date: date.map(str::to_string), items, update_part_prices: true },
            )
        };
        let (plugs, pads, supplier) = (f.plugs, f.pads, f.supplier);

        assert!(attempt(&mut f, vec![], supplier, None).is_err());
        // La deuxième ligne est invalide : la première ne doit pas être enregistrée non plus.
        assert!(attempt(&mut f, vec![item(plugs, 10, 4_500), item(pads, 0, 100)], supplier, None).is_err());
        assert!(attempt(&mut f, vec![item(plugs, 10, 4_500), item(pads, 1, -1)], supplier, None).is_err());
        assert!(attempt(&mut f, vec![item(plugs, 10, 4_500), item(999, 1, 1)], supplier, None).is_err());
        assert!(attempt(&mut f, vec![item(plugs, 10, 4_500)], 999, None).is_err());
        assert!(attempt(&mut f, vec![item(plugs, 10, 4_500)], supplier, Some("20/11/2026")).is_err());
        assert!(attempt(&mut f, vec![item(plugs, 10, 4_500)], supplier, Some("2999-01-01")).is_err());

        f.t.conn.execute("UPDATE parts SET active = 0 WHERE id = ?1", [pads]).unwrap();
        assert!(attempt(&mut f, vec![item(plugs, 10, 4_500), item(pads, 1, 100)], supplier, None).is_err());

        assert_eq!(stock(&f.t, plugs), 5);
        assert_eq!(f.t.count("SELECT COUNT(*) FROM purchases"), 0);
        assert_eq!(f.t.count("SELECT COUNT(*) FROM purchase_items"), 0);
        assert_eq!(f.t.count("SELECT COUNT(*) FROM stock_movements"), 0);
        assert_eq!(f.t.count("SELECT purchase_price FROM parts WHERE reference = 'BG'"), 4_000);
    }

    #[test]
    fn purchases_respect_permissions() {
        let mut f = fixture();
        let vendeur = Some(f.t.add_user("vendeur1", "Vendeur"));
        let magasinier = Some(f.t.add_user("magasinier1", "Magasinier"));
        let input = PurchaseInput { supplier_id: f.supplier, date: None, items: vec![item(f.plugs, 10, 4_500)], update_part_prices: false };

        assert!(matches!(create(&mut f.t.conn, vendeur, &input), Err(AppError::Forbidden(_))));
        assert!(list(&f.t.conn, vendeur, None, None).is_err());
        assert!(create(&mut f.t.conn, None, &input).is_err());
        assert_eq!(stock(&f.t, f.plugs), 5);

        let id = create(&mut f.t.conn, magasinier, &input).unwrap();
        assert_eq!(stock(&f.t, f.plugs), 15);
        // L'annulation est réservée au Propriétaire, même pour celui qui a créé l'achat.
        assert!(matches!(cancel(&mut f.t.conn, magasinier, id), Err(AppError::Forbidden(_))));
        assert_eq!(stock(&f.t, f.plugs), 15);
    }

    #[test]
    fn owner_cancels_a_purchase_with_a_trace() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let id = create(
            &mut f.t.conn,
            owner,
            &PurchaseInput { supplier_id: f.supplier, date: None, items: vec![item(f.plugs, 10, 4_500), item(f.plugs, 5, 4_600)], update_part_prices: false },
        )
        .unwrap();
        assert_eq!(stock(&f.t, f.plugs), 20);

        cancel(&mut f.t.conn, owner, id).unwrap();
        assert_eq!(stock(&f.t, f.plugs), 5);
        assert_eq!(get(&f.t.conn, owner, id).unwrap().purchase.status, "cancelled");
        assert_eq!(f.t.count("SELECT SUM(quantity) FROM stock_movements"), 0);
        assert_eq!(f.t.count("SELECT COUNT(*) FROM stock_movements WHERE quantity < 0 AND reason LIKE 'Annulation%'"), 1);
        assert_eq!(f.t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'purchase.cancelled'"), 1);

        // Pas de double annulation.
        assert!(cancel(&mut f.t.conn, owner, id).is_err());
        assert_eq!(stock(&f.t, f.plugs), 5);
        assert!(cancel(&mut f.t.conn, owner, 999).is_err());
    }

    #[test]
    fn cancellation_never_makes_stock_negative() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let id = create(
            &mut f.t.conn,
            owner,
            &PurchaseInput { supplier_id: f.supplier, date: None, items: vec![item(f.plugs, 2, 4_500), item(f.pads, 6, 18_000)], update_part_prices: false },
        )
        .unwrap();
        // Quatre plaquettes ont été vendues entre-temps.
        f.t.conn.execute("UPDATE parts SET quantity = 2 WHERE id = ?1", [f.pads]).unwrap();

        let refused = cancel(&mut f.t.conn, owner, id).unwrap_err();
        assert!(refused.to_string().contains("négatif"));
        // Rien n'a bougé, pas même la première ligne.
        assert_eq!(stock(&f.t, f.plugs), 7);
        assert_eq!(stock(&f.t, f.pads), 2);
        assert_eq!(get(&f.t.conn, owner, id).unwrap().purchase.status, "valid");
    }

    #[test]
    fn history_can_be_filtered_by_supplier() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let other = suppliers::create(&f.t.conn, owner, &SupplierInput { name: "Autre".into(), ..Default::default() }).unwrap();
        for (supplier, date) in [(f.supplier, "2026-11-01"), (other, "2026-11-05"), (f.supplier, "2026-11-10")] {
            create(
                &mut f.t.conn,
                owner,
                &PurchaseInput { supplier_id: supplier, date: Some(date.into()), items: vec![item(f.plugs, 1, 4_000)], update_part_prices: false },
            )
            .unwrap();
        }
        let all = list(&f.t.conn, owner, None, None).unwrap();
        assert_eq!(all.total, 3);
        assert_eq!(all.items[0].date, "2026-11-10T00:00:00Z", "le plus récent d'abord");

        let mine = list(&f.t.conn, owner, Some(f.supplier), None).unwrap();
        assert_eq!(mine.total, 2);
        assert!(mine.items.iter().all(|p| p.supplier_name == "Moto Pièces"));
        assert_eq!(suppliers::list(&f.t.conn, owner, false).unwrap().iter().find(|s| s.id == f.supplier).unwrap().purchase_count, 2);
    }
}
