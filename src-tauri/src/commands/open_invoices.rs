//! Factures ouvertes : le client emporte des pièces et paie plus tard.
//!
//! Le stock diminue dès qu'une pièce est ajoutée, au prix du jour de l'ajout.
//! Tant que la facture est ouverte, elle ne compte pas dans les ventes. À
//! l'encaissement, elle devient une vente normale avec son numéro de facture.
//!
//! Permissions : `sales.create` ; `sales.cancel` pour abandonner une facture
//! qui contient des pièces. Toute pièce retirée est tracée au journal.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::Serialize;
use tauri::State;

use super::activity;
use super::sales::{self, SaleInput, SaleItemInput, SalePreview};
use crate::auth::permissions;
use crate::auth::session;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const MAX_BUYER_LABEL: usize = 120;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenInvoice {
    pub id: i64,
    pub buyer_label: String,
    pub opened_at: String,
    pub username: String,
    #[serde(flatten)]
    pub amounts: SalePreview,
}

struct Held {
    part_id: i64,
    quantity: i64,
    unit_price: i64,
    purchase_price: i64,
}

fn load_items(conn: &Connection, id: i64) -> AppResult<Vec<Held>> {
    let mut stmt = conn.prepare(
        "SELECT part_id, quantity, unit_price, unit_purchase_price
         FROM open_invoice_items WHERE open_invoice_id = ?1 ORDER BY id",
    )?;
    let items = stmt
        .query_map([id], |r| {
            Ok(Held { part_id: r.get(0)?, quantity: r.get(1)?, unit_price: r.get(2)?, purchase_price: r.get(3)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

fn load_label(conn: &Connection, id: i64) -> AppResult<String> {
    conn.query_row("SELECT buyer_label FROM open_invoices WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::Validation("Cette facture n'est plus ouverte.".into()))
}

/// Prix convenus (vente, achat) par pièce, pour le calcul de la vente.
fn agreed_prices(items: &[Held]) -> HashMap<i64, (i64, i64)> {
    items.iter().map(|i| (i.part_id, (i.unit_price, i.purchase_price))).collect()
}

fn sale_input(items: &[Held], discount_percent: f64, payment_method: &str, buyer_label: &str) -> SaleInput {
    SaleInput {
        items: items.iter().map(|i| SaleItemInput { part_id: i.part_id, quantity: i.quantity }).collect(),
        discount_percent,
        payment_method: payment_method.to_string(),
        buyer_label: Some(buyer_label.to_string()),
    }
}

/// Sort (`delta` > 0) ou remet (`delta` < 0) des pièces en stock, avec un mouvement.
fn move_stock(tx: &Transaction, part_id: i64, delta: i64, label: &str, user_id: i64) -> AppResult<()> {
    tx.execute("UPDATE parts SET quantity = quantity - ?2 WHERE id = ?1", [part_id, delta])?;
    tx.execute(
        "INSERT INTO stock_movements (part_id, type, quantity, date, reason, user_id)
         VALUES (?1, 'sale', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4)",
        rusqlite::params![part_id, -delta, format!("Facture ouverte « {label} »"), user_id],
    )?;
    Ok(())
}

fn log_removed(tx: &Transaction, part_id: i64, quantity: i64, label: &str, user_id: i64) -> AppResult<()> {
    let reference: String = tx.query_row("SELECT reference FROM parts WHERE id = ?1", [part_id], |r| r.get(0))?;
    activity::record(
        tx,
        Some(user_id),
        "open_invoice.removed",
        &format!("{quantity} « {reference} » retirée(s) de la facture ouverte « {label} »"),
    )?;
    Ok(())
}

/// Crée (`id` absent) ou remplace le contenu d'une facture ouverte. Le stock
/// suit la différence avec le contenu précédent.
pub fn save(
    conn: &mut Connection,
    session: Option<i64>,
    id: Option<i64>,
    buyer_label: &str,
    items: &[SaleItemInput],
) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::SALES_CREATE)?;
    let label = buyer_label.trim();
    if label.is_empty() || label.chars().count() > MAX_BUYER_LABEL {
        return Err(AppError::Validation(format!(
            "Indiquez un nom pour la facture ouverte ({MAX_BUYER_LABEL} caractères au plus)."
        )));
    }
    let mut wanted: Vec<(i64, i64)> = Vec::new();
    for item in items {
        if item.quantity <= 0 {
            return Err(AppError::Validation("Chaque quantité doit être supérieure à zéro.".into()));
        }
        match wanted.iter_mut().find(|(part_id, _)| *part_id == item.part_id) {
            Some((_, quantity)) => *quantity += item.quantity,
            None => wanted.push((item.part_id, item.quantity)),
        }
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = match id {
        Some(id) => {
            load_label(&tx, id)?;
            tx.execute("UPDATE open_invoices SET buyer_label = ?2 WHERE id = ?1", rusqlite::params![id, label])?;
            id
        }
        None => {
            tx.execute(
                "INSERT INTO open_invoices (buyer_label, opened_at, user_id)
                 VALUES (?1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?2)",
                rusqlite::params![label, actor.id],
            )?;
            tx.last_insert_rowid()
        }
    };

    let current = load_items(&tx, id)?;
    for old in &current {
        if !wanted.iter().any(|(part_id, _)| *part_id == old.part_id) {
            tx.execute(
                "DELETE FROM open_invoice_items WHERE open_invoice_id = ?1 AND part_id = ?2",
                [id, old.part_id],
            )?;
            move_stock(&tx, old.part_id, -old.quantity, label, actor.id)?;
            log_removed(&tx, old.part_id, old.quantity, label, actor.id)?;
        }
    }
    for (part_id, quantity) in wanted {
        let old = current.iter().find(|i| i.part_id == part_id);
        let delta = quantity - old.map_or(0, |i| i.quantity);
        if delta == 0 {
            continue;
        }
        if delta > 0 {
            let part: Option<(String, i64, i64)> = tx
                .query_row("SELECT reference, quantity, active FROM parts WHERE id = ?1", [part_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()?;
            let Some((reference, in_stock, active)) = part else {
                return Err(AppError::Validation("Une pièce de la facture est introuvable.".into()));
            };
            if active == 0 {
                return Err(AppError::Validation(format!("La pièce « {reference} » est désactivée.")));
            }
            if delta > in_stock {
                return Err(AppError::Validation(format!(
                    "Stock insuffisant pour « {reference} » : {} encore disponible(s).",
                    in_stock.max(0)
                )));
            }
        }
        if old.is_some() {
            tx.execute(
                "UPDATE open_invoice_items SET quantity = ?3 WHERE open_invoice_id = ?1 AND part_id = ?2",
                [id, part_id, quantity],
            )?;
        } else {
            tx.execute(
                "INSERT INTO open_invoice_items (open_invoice_id, part_id, quantity, unit_price, unit_purchase_price)
                 SELECT ?1, id, ?3, sell_price, purchase_price FROM parts WHERE id = ?2",
                [id, part_id, quantity],
            )?;
        }
        move_stock(&tx, part_id, delta, label, actor.id)?;
        if delta < 0 {
            log_removed(&tx, part_id, -delta, label, actor.id)?;
        }
    }
    tx.commit()?;
    Ok(id)
}

/// Une facture ouverte, avec ses montants et la remise envisagée.
pub fn get(conn: &Connection, session: Option<i64>, id: i64, discount_percent: f64) -> AppResult<OpenInvoice> {
    let actor = session::authorize(conn, session, permissions::SALES_CREATE)?;
    let buyer_label = load_label(conn, id)?;
    let (opened_at, username) = conn.query_row(
        "SELECT o.opened_at, u.username FROM open_invoices o JOIN users u ON u.id = o.user_id WHERE o.id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let items = load_items(conn, id)?;
    let amounts = if items.is_empty() {
        SalePreview { lines: vec![], total_ht: 0, total_vat: 0, total_ttc: 0, vat_by_rate: vec![] }
    } else {
        let input = sale_input(&items, discount_percent, "cash", &buyer_label);
        sales::to_preview(sales::compute(conn, &actor, &input, Some(&agreed_prices(&items)))?)
    };
    Ok(OpenInvoice { id, buyer_label, opened_at, username, amounts })
}

pub fn list(conn: &Connection, session: Option<i64>) -> AppResult<Vec<OpenInvoice>> {
    session::authorize(conn, session, permissions::SALES_CREATE)?;
    let ids = conn
        .prepare("SELECT id FROM open_invoices ORDER BY id DESC")?
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    ids.into_iter().map(|id| get(conn, session, id, 0.0)).collect()
}

/// Encaisse la facture : elle devient une vente. Renvoie l'identifiant de la vente.
pub fn pay(
    conn: &mut Connection,
    session: Option<i64>,
    id: i64,
    discount_percent: f64,
    payment_method: &str,
) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::SALES_CREATE)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let label = load_label(&tx, id)?;
    let items = load_items(&tx, id)?;
    let input = sale_input(&items, discount_percent, payment_method, &label);
    let computed = sales::compute(&tx, &actor, &input, Some(&agreed_prices(&items)))?;
    // Les pièces sont déjà sorties du stock.
    let sale_id = sales::record(&tx, &actor, &computed, payment_method, false)?;
    tx.execute("DELETE FROM open_invoice_items WHERE open_invoice_id = ?1", [id])?;
    tx.execute("DELETE FROM open_invoices WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(sale_id)
}

/// Abandonne une facture ouverte : toutes ses pièces reviennent en stock.
pub fn cancel(conn: &mut Connection, session: Option<i64>, id: i64) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::SALES_CREATE)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let label = load_label(&tx, id)?;
    let items = load_items(&tx, id)?;
    if !items.is_empty() {
        actor.require(permissions::SALES_CANCEL)?;
    }
    for item in &items {
        move_stock(&tx, item.part_id, -item.quantity, &label, actor.id)?;
    }
    tx.execute("DELETE FROM open_invoice_items WHERE open_invoice_id = ?1", [id])?;
    tx.execute("DELETE FROM open_invoices WHERE id = ?1", [id])?;
    activity::record(
        &tx,
        Some(actor.id),
        "open_invoice.cancelled",
        &format!("Facture ouverte « {label} » annulée, pièces remises en stock"),
    )?;
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn save_open_invoice(
    state: State<'_, AppState>,
    id: Option<i64>,
    buyer_label: String,
    items: Vec<SaleItemInput>,
) -> AppResult<i64> {
    let mut conn = state.conn()?;
    save(&mut conn, state.session_user(), id, &buyer_label, &items)
}

#[tauri::command]
pub fn get_open_invoice(state: State<'_, AppState>, id: i64, discount_percent: f64) -> AppResult<OpenInvoice> {
    let conn = state.conn()?;
    get(&conn, state.session_user(), id, discount_percent)
}

#[tauri::command]
pub fn list_open_invoices(state: State<'_, AppState>) -> AppResult<Vec<OpenInvoice>> {
    let conn = state.conn()?;
    list(&conn, state.session_user())
}

#[tauri::command]
pub fn pay_open_invoice(
    state: State<'_, AppState>,
    id: i64,
    discount_percent: f64,
    payment_method: String,
) -> AppResult<i64> {
    let mut conn = state.conn()?;
    pay(&mut conn, state.session_user(), id, discount_percent, &payment_method)
}

#[tauri::command]
pub fn cancel_open_invoice(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let mut conn = state.conn()?;
    cancel(&mut conn, state.session_user(), id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::settings::{self, Settings};
    use crate::services::vat::PriceMode;
    use crate::test_support::TestDb;

    fn fixture() -> (TestDb, i64, i64) {
        let mut t = TestDb::new();
        settings::update(&mut t.conn, Some(t.owner), &Settings { price_mode: PriceMode::Ht, ..Settings::default() })
            .unwrap();
        let rate = t.add_rate("Normal", 19.0);
        let a = t.add_part("A", "Bougie", rate, 10, 10_000, 6_000);
        let b = t.add_part("B", "Huile", rate, 5, 20_000, 12_000);
        (t, a, b)
    }

    fn items(list: &[(i64, i64)]) -> Vec<SaleItemInput> {
        list.iter().map(|&(part_id, quantity)| SaleItemInput { part_id, quantity }).collect()
    }

    fn stock(t: &TestDb, part: i64) -> i64 {
        t.count(&format!("SELECT quantity FROM parts WHERE id = {part}"))
    }

    #[test]
    fn stock_leaves_once_and_the_sale_exists_only_after_payment() {
        let (mut t, a, b) = fixture();
        let owner = Some(t.owner);
        let id = save(&mut t.conn, owner, None, " Ali ", &items(&[(a, 2)])).unwrap();
        save(&mut t.conn, owner, Some(id), "Ali", &items(&[(a, 3), (b, 1)])).unwrap();
        assert_eq!((stock(&t, a), stock(&t, b)), (7, 4));
        assert_eq!(t.count("SELECT COUNT(*) FROM sales"), 0);

        // Le prix convenu ne change pas avec la fiche.
        t.conn.execute("UPDATE parts SET sell_price = 99000, quantity = 0", []).unwrap();
        assert_eq!(get(&t.conn, owner, id, 0.0).unwrap().amounts.total_ht, 50_000);
        assert_eq!(list(&t.conn, owner).unwrap().len(), 1);

        let sale_id = pay(&mut t.conn, owner, id, 0.0, "cash").unwrap();
        assert_eq!((stock(&t, a), stock(&t, b)), (0, 0));
        let sale = sales::get(&t.conn, owner, sale_id).unwrap();
        assert_eq!(sale.total_ttc, 59_500);
        assert_eq!(sale.buyer_label.as_deref(), Some("Ali"));
        assert_eq!(sale.invoice_number, "FAC-000001");
        assert_eq!(t.count("SELECT COUNT(*) FROM open_invoice_items"), 0);
        // Encaisser deux fois est impossible.
        assert!(pay(&mut t.conn, owner, id, 0.0, "cash").is_err());
    }

    #[test]
    fn removing_or_cancelling_gives_the_stock_back() {
        let (mut t, a, b) = fixture();
        let owner = Some(t.owner);
        let id = save(&mut t.conn, owner, None, "Ali", &items(&[(a, 4), (b, 2)])).unwrap();
        save(&mut t.conn, owner, Some(id), "Ali", &items(&[(a, 1)])).unwrap();
        assert_eq!((stock(&t, a), stock(&t, b)), (9, 5));
        cancel(&mut t.conn, owner, id).unwrap();
        assert_eq!((stock(&t, a), stock(&t, b)), (10, 5));
        assert_eq!(t.count("SELECT COALESCE(SUM(quantity), 0) FROM stock_movements"), 0);
        assert!(list(&t.conn, owner).unwrap().is_empty());
    }

    #[test]
    fn refusals_change_nothing() {
        let (mut t, a, b) = fixture();
        let owner = Some(t.owner);
        assert!(save(&mut t.conn, owner, None, "  ", &items(&[(a, 1)])).is_err());
        assert!(save(&mut t.conn, owner, None, "Ali", &items(&[(a, 1), (b, 6)])).is_err());
        assert_eq!(stock(&t, a), 10);
        assert!(list(&t.conn, owner).unwrap().is_empty());

        let id = save(&mut t.conn, owner, None, "Ali", &[]).unwrap();
        assert!(pay(&mut t.conn, owner, id, 0.0, "cash").is_err(), "facture vide");
        save(&mut t.conn, owner, Some(id), "Ali", &items(&[(a, 1)])).unwrap();
        let seller = Some(t.add_user("vendeur", "Vendeur"));
        let keeper = Some(t.add_user("magasinier", "Magasinier"));
        assert!(list(&t.conn, keeper).is_err());
        assert!(cancel(&mut t.conn, seller, id).is_err(), "pas le droit d'annuler");
        assert!(pay(&mut t.conn, seller, id, 50.0, "cash").is_err(), "remise trop forte");
        assert!(pay(&mut t.conn, seller, id, 5.0, "cash").is_ok());
    }
}
