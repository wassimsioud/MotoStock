//! Stock (section 4.5) : journal des mouvements, ajustements manuels,
//! inventaire, alertes et tableau de bord.
//!
//! Tout changement de quantité passe par une ligne de `stock_movements`, dans
//! la même transaction que la mise à jour de la pièce.

use std::collections::HashSet;

use rusqlite::types::ToSql;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::activity;
use crate::auth::{permissions, session};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const PAGE_SIZE: i64 = 100;
const MOVEMENT_TYPES: &[&str] = &["purchase", "sale", "return", "adjustment"];

// ---------------------------------------------------------------------------
// Ajustement manuel
// ---------------------------------------------------------------------------

/// Ajuste le stock d'une pièce de `delta` unités (casse, perte, correction).
/// Le motif est obligatoire. Renvoie la nouvelle quantité.
///
/// C'est la seule opération qui peut rendre un stock négatif : elle exige la
/// permission `stock.adjust` et un motif (section 16.2).
pub fn adjust(
    conn: &mut Connection,
    session: Option<i64>,
    part_id: i64,
    delta: i64,
    reason: &str,
) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::STOCK_ADJUST)?;
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(AppError::Validation("Le motif de l'ajustement est obligatoire.".into()));
    }
    if reason.chars().count() > 200 {
        return Err(AppError::Validation("Le motif doit contenir 200 caractères au plus.".into()));
    }
    if delta == 0 {
        return Err(AppError::Validation("La quantité à ajouter ou retirer ne peut pas être zéro.".into()));
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let part: Option<(String, i64)> = tx
        .query_row("SELECT reference, quantity FROM parts WHERE id = ?1", [part_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((reference, before)) = part else {
        return Err(AppError::Validation("Pièce introuvable.".into()));
    };
    let after = before
        .checked_add(delta)
        .ok_or_else(|| AppError::Validation("Quantité trop grande.".into()))?;

    tx.execute("UPDATE parts SET quantity = ?2 WHERE id = ?1", [part_id, after])?;
    tx.execute(
        "INSERT INTO stock_movements (part_id, type, quantity, date, reason, user_id)
         VALUES (?1, 'adjustment', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4)",
        rusqlite::params![part_id, delta, reason, actor.id],
    )?;
    activity::record(
        &tx,
        Some(actor.id),
        "stock.adjusted",
        &format!("Stock de « {reference} » ajusté de {delta:+} ({before} → {after}) ; motif : {reason}"),
    )?;
    tx.commit()?;
    Ok(after)
}

// ---------------------------------------------------------------------------
// Journal des mouvements
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovementQuery {
    pub part_id: Option<i64>,
    /// `purchase`, `sale`, `return` ou `adjustment`.
    pub kind: Option<String>,
    /// Jours `AAAA-MM-JJ`, en heure locale.
    pub from: Option<String>,
    pub to: Option<String>,
    pub page: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Movement {
    pub id: i64,
    pub date: String,
    pub part_id: i64,
    pub reference: String,
    pub name: String,
    pub kind: String,
    pub quantity: i64,
    pub reason: Option<String>,
    pub username: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovementPage {
    pub items: Vec<Movement>,
    pub total: i64,
}

fn non_empty(text: &Option<String>) -> Option<&str> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

pub fn movements(conn: &Connection, session: Option<i64>, query: &MovementQuery) -> AppResult<MovementPage> {
    session::authorize(conn, session, permissions::PARTS_VIEW)?;
    let kind = non_empty(&query.kind);
    if let Some(kind) = kind {
        if !MOVEMENT_TYPES.contains(&kind) {
            return Err(AppError::Validation(format!("Type de mouvement inconnu : « {kind} ».")));
        }
    }
    let (from, to) = (non_empty(&query.from), non_empty(&query.to));
    const WHERE: &str = "WHERE (?1 IS NULL OR m.part_id = ?1) AND (?2 IS NULL OR m.type = ?2)
           AND (?3 IS NULL OR date(m.date, 'localtime') >= ?3)
           AND (?4 IS NULL OR date(m.date, 'localtime') <= ?4)";
    let filters: [&dyn ToSql; 4] = [&query.part_id, &kind, &from, &to];

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM stock_movements m {WHERE}"),
        filters.as_slice(),
        |r| r.get(0),
    )?;
    let offset = (query.page.unwrap_or(1).max(1) - 1) * PAGE_SIZE;
    let mut stmt = conn.prepare(&format!(
        "SELECT m.id, m.date, m.part_id, p.reference, p.name, m.type, m.quantity, m.reason, u.username
         FROM stock_movements m JOIN parts p ON p.id = m.part_id JOIN users u ON u.id = m.user_id
         {WHERE} ORDER BY m.id DESC LIMIT ?5 OFFSET ?6"
    ))?;
    let params: [&dyn ToSql; 6] = [&query.part_id, &kind, &from, &to, &PAGE_SIZE, &offset];
    let items = stmt
        .query_map(params.as_slice(), |r| {
            Ok(Movement {
                id: r.get(0)?,
                date: r.get(1)?,
                part_id: r.get(2)?,
                reference: r.get(3)?,
                name: r.get(4)?,
                kind: r.get(5)?,
                quantity: r.get(6)?,
                reason: r.get(7)?,
                username: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(MovementPage { items, total })
}

// ---------------------------------------------------------------------------
// Inventaire
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryCount {
    pub part_id: i64,
    /// Quantité réellement comptée en rayon.
    pub counted: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryLine {
    pub part_id: i64,
    pub reference: String,
    pub name: String,
    /// Quantité attendue d'après le logiciel.
    pub expected: i64,
    pub counted: i64,
    /// Écart : compté − attendu.
    pub gap: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryReport {
    pub checked: usize,
    pub adjusted: usize,
    pub lines: Vec<InventoryLine>,
}

/// Valide un inventaire : pour chaque pièce comptée, l'écart avec le stock du
/// logiciel est corrigé par un ajustement tracé. Les pièces sans écart ne
/// génèrent aucun mouvement. Tout est fait dans une seule transaction.
pub fn apply_inventory(
    conn: &mut Connection,
    session: Option<i64>,
    counts: &[InventoryCount],
    note: Option<&str>,
) -> AppResult<InventoryReport> {
    let actor = session::authorize(conn, session, permissions::STOCK_INVENTORY)?;
    if counts.is_empty() {
        return Err(AppError::Validation("L'inventaire ne contient aucune pièce.".into()));
    }
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    let mut seen = HashSet::new();
    for count in counts {
        if count.counted < 0 {
            return Err(AppError::Validation("Une quantité comptée ne peut pas être négative.".into()));
        }
        if !seen.insert(count.part_id) {
            return Err(AppError::Validation("Une même pièce figure deux fois dans l'inventaire.".into()));
        }
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut lines = Vec::with_capacity(counts.len());
    for count in counts {
        let part: Option<(String, String, i64)> = tx
            .query_row("SELECT reference, name, quantity FROM parts WHERE id = ?1", [count.part_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((reference, name, expected)) = part else {
            return Err(AppError::Validation("Une pièce de l'inventaire est introuvable.".into()));
        };
        let gap = count.counted - expected;
        if gap != 0 {
            let reason = match note {
                Some(note) => format!("Inventaire ({note}) : compté {}, attendu {expected}", count.counted),
                None => format!("Inventaire : compté {}, attendu {expected}", count.counted),
            };
            tx.execute("UPDATE parts SET quantity = ?2 WHERE id = ?1", [count.part_id, count.counted])?;
            tx.execute(
                "INSERT INTO stock_movements (part_id, type, quantity, date, reason, user_id)
                 VALUES (?1, 'adjustment', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4)",
                rusqlite::params![count.part_id, gap, reason, actor.id],
            )?;
        }
        lines.push(InventoryLine { part_id: count.part_id, reference, name, expected, counted: count.counted, gap });
    }
    let adjusted = lines.iter().filter(|l| l.gap != 0).count();
    activity::record(
        &tx,
        Some(actor.id),
        "stock.inventory",
        &format!(
            "Inventaire validé{} : {} pièce(s) comptée(s), {adjusted} écart(s) corrigé(s)",
            note.map(|n| format!(" ({n})")).unwrap_or_default(),
            lines.len()
        ),
    )?;
    tx.commit()?;
    Ok(InventoryReport { checked: lines.len(), adjusted, lines })
}

// ---------------------------------------------------------------------------
// Tableau de bord
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    /// Nombre de pièces actives, en stock faible et en rupture (`parts.view`).
    pub part_count: Option<i64>,
    pub low_stock_count: Option<i64>,
    pub out_of_stock_count: Option<i64>,
    /// Ventes validées du jour (`reports.view`).
    pub today_sale_count: Option<i64>,
    pub today_sales_ttc: Option<i64>,
    /// Valeur du stock au prix d'achat et au prix de vente (`reports.financial`).
    pub stock_value_purchase: Option<i64>,
    pub stock_value_sell: Option<i64>,
}

/// Chaque chiffre n'est renvoyé que si le profil a la permission correspondante.
pub fn dashboard(conn: &Connection, session: Option<i64>) -> AppResult<Dashboard> {
    let actor = session::authenticate(conn, session)?;
    let mut board = Dashboard {
        part_count: None,
        low_stock_count: None,
        out_of_stock_count: None,
        today_sale_count: None,
        today_sales_ttc: None,
        stock_value_purchase: None,
        stock_value_sell: None,
    };
    if actor.has(permissions::PARTS_VIEW) {
        let (parts, low, out): (i64, i64, i64) = conn.query_row(
            "SELECT COUNT(*),
                    COALESCE(SUM(quantity > 0 AND quantity <= min_stock), 0),
                    COALESCE(SUM(quantity <= 0), 0)
             FROM parts WHERE active = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        board.part_count = Some(parts);
        board.low_stock_count = Some(low);
        board.out_of_stock_count = Some(out);
    }
    if actor.has(permissions::REPORTS_VIEW) {
        let (count, total): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(total_ttc), 0) FROM sales
             WHERE status = 'valid' AND date(date, 'localtime') = date('now', 'localtime')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        board.today_sale_count = Some(count);
        board.today_sales_ttc = Some(total);
    }
    if actor.has(permissions::REPORTS_FINANCIAL) {
        let (purchase, sell): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(MAX(quantity, 0) * purchase_price), 0),
                    COALESCE(SUM(MAX(quantity, 0) * sell_price), 0)
             FROM parts WHERE active = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        board.stock_value_purchase = Some(purchase);
        board.stock_value_sell = Some(sell);
    }
    Ok(board)
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn adjust_stock(state: State<'_, AppState>, part_id: i64, delta: i64, reason: String) -> AppResult<i64> {
    let mut conn = state.conn()?;
    adjust(&mut conn, state.session_user(), part_id, delta, &reason)
}

#[tauri::command]
pub fn list_stock_movements(state: State<'_, AppState>, query: MovementQuery) -> AppResult<MovementPage> {
    let conn = state.conn()?;
    movements(&conn, state.session_user(), &query)
}

#[tauri::command]
pub fn validate_inventory(
    state: State<'_, AppState>,
    counts: Vec<InventoryCount>,
    note: Option<String>,
) -> AppResult<InventoryReport> {
    let mut conn = state.conn()?;
    apply_inventory(&mut conn, state.session_user(), &counts, note.as_deref())
}

#[tauri::command]
pub fn get_dashboard(state: State<'_, AppState>) -> AppResult<Dashboard> {
    let conn = state.conn()?;
    dashboard(&conn, state.session_user())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    fn stock(t: &TestDb, part: i64) -> i64 {
        t.conn.query_row("SELECT quantity FROM parts WHERE id = ?1", [part], |r| r.get(0)).unwrap()
    }

    #[test]
    fn adjustment_changes_stock_with_a_mandatory_reason() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let part = t.add_part("BG", "Bougie", rate, 10, 9_000, 4_000);
        let owner = Some(t.owner);

        assert_eq!(adjust(&mut t.conn, owner, part, -2, " Casse en rayon ").unwrap(), 8);
        assert_eq!(adjust(&mut t.conn, owner, part, 5, "Retrouvées en réserve").unwrap(), 13);
        assert_eq!(stock(&t, part), 13);

        assert!(adjust(&mut t.conn, owner, part, -1, "   ").is_err(), "motif obligatoire");
        assert!(adjust(&mut t.conn, owner, part, 0, "Rien").is_err());
        assert!(adjust(&mut t.conn, owner, 999, 1, "Inconnue").is_err());
        assert_eq!(stock(&t, part), 13);

        let page = movements(&t.conn, owner, &MovementQuery::default()).unwrap();
        assert_eq!(page.total, 2);
        assert_eq!((page.items[0].quantity, page.items[0].kind.as_str()), (5, "adjustment"));
        assert_eq!(page.items[1].reason.as_deref(), Some("Casse en rayon"));
        let details: String = t
            .conn
            .query_row("SELECT details FROM activity_log WHERE action = 'stock.adjusted' ORDER BY id LIMIT 1", [], |r| r.get(0))
            .unwrap();
        assert!(details.contains("-2 (10 → 8)"));
    }

    /// Règle 16.2 : le stock ne devient négatif qu'avec `stock.adjust` et un motif.
    #[test]
    fn only_stock_adjust_can_make_stock_negative() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let part = t.add_part("BG", "Bougie", rate, 1, 9_000, 4_000);
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));
        let magasinier = Some(t.add_user("magasinier1", "Magasinier"));

        assert!(matches!(adjust(&mut t.conn, vendeur, part, -5, "Tentative"), Err(AppError::Forbidden(_))));
        assert!(adjust(&mut t.conn, None, part, -5, "Tentative").is_err());
        assert_eq!(stock(&t, part), 1);

        assert_eq!(adjust(&mut t.conn, magasinier, part, -3, "Erreur de comptage constatée").unwrap(), -2);
        assert_eq!(stock(&t, part), -2);
    }

    #[test]
    fn movement_journal_is_filterable() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let plugs = t.add_part("BG", "Bougie", rate, 10, 9_000, 4_000);
        let oil = t.add_part("HU", "Huile", rate, 10, 9_000, 4_000);
        let owner = Some(t.owner);
        adjust(&mut t.conn, owner, plugs, -1, "Casse").unwrap();
        adjust(&mut t.conn, owner, oil, 2, "Correction").unwrap();
        t.conn
            .execute(
                "INSERT INTO stock_movements (part_id, type, quantity, date, reason, user_id)
                 VALUES (?1, 'sale', -1, '2026-01-10T10:00:00Z', 'Vente FAC-1', ?2)",
                [plugs, t.owner],
            )
            .unwrap();

        let run = |q: MovementQuery| movements(&t.conn, owner, &q).unwrap().total;
        assert_eq!(run(MovementQuery::default()), 3);
        assert_eq!(run(MovementQuery { part_id: Some(plugs), ..Default::default() }), 2);
        assert_eq!(run(MovementQuery { kind: Some("sale".into()), ..Default::default() }), 1);
        assert_eq!(run(MovementQuery { kind: Some("adjustment".into()), part_id: Some(oil), ..Default::default() }), 1);
        assert_eq!(run(MovementQuery { from: Some("2026-01-01".into()), to: Some("2026-01-31".into()), ..Default::default() }), 1);
        assert!(movements(&t.conn, owner, &MovementQuery { kind: Some("vol".into()), ..Default::default() }).is_err());
        assert!(movements(&t.conn, None, &MovementQuery::default()).is_err());
    }

    /// Validation de l'étape 7 : les écarts d'inventaire se corrigent par ajustement tracé.
    #[test]
    fn inventory_gaps_are_fixed_by_traced_adjustments() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let plugs = t.add_part("BG", "Bougie", rate, 10, 9_000, 4_000);
        let oil = t.add_part("HU", "Huile", rate, 5, 9_000, 4_000);
        let pads = t.add_part("PL", "Plaquettes", rate, 3, 9_000, 4_000);
        let magasinier = Some(t.add_user("magasinier1", "Magasinier"));

        let report = apply_inventory(
            &mut t.conn,
            magasinier,
            &[
                InventoryCount { part_id: plugs, counted: 8 },
                InventoryCount { part_id: oil, counted: 5 },
                InventoryCount { part_id: pads, counted: 4 },
            ],
            Some(" Fin d'année "),
        )
        .unwrap();

        assert_eq!((report.checked, report.adjusted), (3, 2));
        let gaps: Vec<i64> = report.lines.iter().map(|l| l.gap).collect();
        assert_eq!(gaps, vec![-2, 0, 1]);
        assert_eq!((stock(&t, plugs), stock(&t, oil), stock(&t, pads)), (8, 5, 4));

        // Un mouvement par écart, aucun pour la pièce sans écart.
        let moves: Vec<(i64, i64, String)> = t
            .conn
            .prepare("SELECT part_id, quantity, reason FROM stock_movements WHERE type = 'adjustment' ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(moves.len(), 2);
        assert_eq!((moves[0].0, moves[0].1), (plugs, -2));
        assert_eq!(moves[0].2, "Inventaire (Fin d'année) : compté 8, attendu 10");
        assert_eq!((moves[1].0, moves[1].1), (pads, 1));
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'stock.inventory'"), 1);
    }

    #[test]
    fn invalid_inventory_changes_nothing() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let plugs = t.add_part("BG", "Bougie", rate, 10, 9_000, 4_000);
        let owner = Some(t.owner);
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));
        let count = |part_id, counted| InventoryCount { part_id, counted };

        assert!(matches!(apply_inventory(&mut t.conn, vendeur, &[count(plugs, 1)], None), Err(AppError::Forbidden(_))));
        assert!(apply_inventory(&mut t.conn, owner, &[], None).is_err());
        assert!(apply_inventory(&mut t.conn, owner, &[count(plugs, -1)], None).is_err());
        assert!(apply_inventory(&mut t.conn, owner, &[count(plugs, 1), count(plugs, 2)], None).is_err());
        // La seconde ligne est invalide : la première ne doit pas être appliquée.
        assert!(apply_inventory(&mut t.conn, owner, &[count(plugs, 1), count(999, 2)], None).is_err());

        assert_eq!(stock(&t, plugs), 10);
        assert_eq!(t.count("SELECT COUNT(*) FROM stock_movements"), 0);
    }

    #[test]
    fn dashboard_shows_only_what_the_profile_may_see() {
        let t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        t.add_part("A", "Normale", rate, 10, 10_000, 6_000);
        t.add_part("B", "Faible", rate, 2, 5_000, 3_000);
        t.add_part("C", "Rupture", rate, 0, 5_000, 3_000);
        let inactive = t.add_part("D", "Désactivée", rate, 50, 5_000, 3_000);
        t.conn.execute("UPDATE parts SET min_stock = 3", []).unwrap();
        t.conn.execute("UPDATE parts SET active = 0 WHERE id = ?1", [inactive]).unwrap();
        t.conn
            .execute_batch(
                "INSERT INTO sales (invoice_number, date, total_ht, total_vat, total_ttc, payment_method, user_id)
                 VALUES ('F1', strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), 100, 19, 119, 'cash', 1),
                        ('F2', strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), 200, 38, 238, 'cash', 1),
                        ('F3', '2020-01-01T10:00:00Z', 500, 95, 595, 'cash', 1);
                 UPDATE sales SET status = 'cancelled' WHERE invoice_number = 'F2';",
            )
            .unwrap();

        let owner = dashboard(&t.conn, Some(t.owner)).unwrap();
        assert_eq!((owner.part_count, owner.low_stock_count, owner.out_of_stock_count), (Some(3), Some(1), Some(1)));
        assert_eq!((owner.today_sale_count, owner.today_sales_ttc), (Some(1), Some(119)));
        assert_eq!(owner.stock_value_purchase, Some(10 * 6_000 + 2 * 3_000));
        assert_eq!(owner.stock_value_sell, Some(10 * 10_000 + 2 * 5_000));

        // Critère d'acceptation : le Vendeur ne voit ni valeur du stock ni chiffres de ventes.
        let vendeur = dashboard(&t.conn, Some(t.add_user("vendeur1", "Vendeur"))).unwrap();
        assert_eq!(vendeur.low_stock_count, Some(1));
        assert_eq!((vendeur.stock_value_purchase, vendeur.stock_value_sell), (None, None));
        assert_eq!((vendeur.today_sale_count, vendeur.today_sales_ttc), (None, None));
        assert!(dashboard(&t.conn, None).is_err());
    }
}
