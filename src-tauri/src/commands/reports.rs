//! Rapports et statistiques (section 4.6), et export des tableaux.
//!
//! Tous les chiffres sont hors TVA pour les marges (section 14.2), ne comptent
//! pas les ventes annulées et déduisent les retours. Les périodes sont des
//! jours `AAAA-MM-JJ` en heure locale.
//!
//! Permissions : `reports.view` pour les rapports de ventes,
//! `reports.financial` en plus pour voir les marges et la valeur du stock,
//! `data.export` pour exporter.

use std::path::Path;

use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use super::settings;
use crate::auth::{permissions, session};
use crate::error::{AppError, AppResult};
use crate::services::table_export::{Cell, Table};
use crate::state::AppState;

/// Lignes de vente nettes des retours, sur une période (?1 à ?2).
/// Les montants d'une ligne partiellement retournée sont réduits au prorata.
const NET_ITEMS: &str = "WITH items AS (
    SELECT s.id AS sale_id, s.date AS date, i.part_id AS part_id, i.quantity AS quantity,
           i.quantity - COALESCE((SELECT SUM(r.quantity) FROM returns r
                                  WHERE r.sale_id = i.sale_id AND r.part_id = i.part_id), 0) AS net_qty,
           i.total_ht AS total_ht, i.vat_amount AS vat_amount, i.unit_purchase_price AS unit_purchase_price
    FROM sale_items i JOIN sales s ON s.id = i.sale_id
    WHERE s.status = 'valid' AND date(s.date, 'localtime') BETWEEN ?1 AND ?2
), net AS (
    SELECT sale_id, date, part_id, net_qty,
           CAST(ROUND(total_ht * 1.0 * net_qty / quantity) AS INTEGER) AS ht,
           CAST(ROUND(vat_amount * 1.0 * net_qty / quantity) AS INTEGER) AS vat,
           unit_purchase_price * net_qty AS cost
    FROM items
)";

fn validate_period(conn: &Connection, from: &str, to: &str) -> AppResult<()> {
    let valid: bool = conn.query_row(
        "SELECT date(?1) IS NOT NULL AND date(?1) = ?1 AND date(?2) IS NOT NULL AND date(?2) = ?2 AND ?1 <= ?2",
        [from, to],
        |r| r.get(0),
    )?;
    if !valid {
        return Err(AppError::Validation(
            "Période invalide : choisissez une date de début et une date de fin, dans l'ordre.".into(),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Ventes par période
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PeriodRow {
    /// Jour `2026-11-26`, semaine `2026-S47` ou mois `2026-11`.
    pub period: String,
    pub sale_count: i64,
    pub quantity: i64,
    pub total_ht: i64,
    pub total_vat: i64,
    pub total_ttc: i64,
    /// Marge hors taxes ; absente sans `reports.financial`.
    pub margin: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesReport {
    pub rows: Vec<PeriodRow>,
    pub totals: PeriodRow,
}

/// Ventes regroupées par `day`, `week` ou `month`.
pub fn sales_by_period(
    conn: &Connection,
    session: Option<i64>,
    from: &str,
    to: &str,
    group: &str,
) -> AppResult<SalesReport> {
    let actor = session::authorize(conn, session, permissions::REPORTS_VIEW)?;
    validate_period(conn, from, to)?;
    let period = match group {
        "day" => "date(date, 'localtime')",
        "week" => "strftime('%Y-S%W', date, 'localtime')",
        "month" => "strftime('%Y-%m', date, 'localtime')",
        other => return Err(AppError::Validation(format!("Regroupement inconnu : « {other} »."))),
    };
    let show_margin = actor.has(permissions::REPORTS_FINANCIAL);

    let mut stmt = conn.prepare(&format!(
        "{NET_ITEMS}
         SELECT {period} AS period, COUNT(DISTINCT sale_id), SUM(net_qty), SUM(ht), SUM(vat), SUM(ht) - SUM(cost)
         FROM net GROUP BY period ORDER BY period"
    ))?;
    let rows = stmt
        .query_map([from, to], |r| {
            let (ht, vat, margin): (i64, i64, i64) = (r.get(3)?, r.get(4)?, r.get(5)?);
            Ok(PeriodRow {
                period: r.get(0)?,
                sale_count: r.get(1)?,
                quantity: r.get(2)?,
                total_ht: ht,
                total_vat: vat,
                total_ttc: ht + vat,
                margin: show_margin.then_some(margin),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let sale_count: i64 = conn.query_row(
        &format!("{NET_ITEMS} SELECT COUNT(DISTINCT sale_id) FROM net"),
        [from, to],
        |r| r.get(0),
    )?;
    let totals = PeriodRow {
        period: "Total".into(),
        sale_count,
        quantity: rows.iter().map(|r| r.quantity).sum(),
        total_ht: rows.iter().map(|r| r.total_ht).sum(),
        total_vat: rows.iter().map(|r| r.total_vat).sum(),
        total_ttc: rows.iter().map(|r| r.total_ttc).sum(),
        margin: show_margin.then(|| rows.iter().filter_map(|r| r.margin).sum()),
    };
    Ok(SalesReport { rows, totals })
}

// ---------------------------------------------------------------------------
// Pièces vendues et marges
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartSalesRow {
    pub part_id: i64,
    pub reference: String,
    pub name: String,
    pub quantity: i64,
    pub total_ht: i64,
    /// Marge hors taxes ; absente sans `reports.financial`.
    pub margin: Option<i64>,
}

/// Pièces vendues sur la période, de la plus vendue à la moins vendue.
pub fn sales_by_part(
    conn: &Connection,
    session: Option<i64>,
    from: &str,
    to: &str,
    limit: Option<i64>,
) -> AppResult<Vec<PartSalesRow>> {
    let actor = session::authorize(conn, session, permissions::REPORTS_VIEW)?;
    validate_period(conn, from, to)?;
    let show_margin = actor.has(permissions::REPORTS_FINANCIAL);
    let limit = limit.unwrap_or(200).clamp(1, 5_000);

    let mut stmt = conn.prepare(&format!(
        "{NET_ITEMS}
         SELECT n.part_id, p.reference, p.name, SUM(n.net_qty) AS sold, SUM(n.ht), SUM(n.ht) - SUM(n.cost)
         FROM net n JOIN parts p ON p.id = n.part_id
         GROUP BY n.part_id HAVING sold > 0
         ORDER BY sold DESC, SUM(n.ht) DESC, p.reference LIMIT ?3"
    ))?;
    let rows = stmt
        .query_map(rusqlite::params![from, to, limit], |r| {
            let margin: i64 = r.get(5)?;
            Ok(PartSalesRow {
                part_id: r.get(0)?,
                reference: r.get(1)?,
                name: r.get(2)?,
                quantity: r.get(3)?,
                total_ht: r.get(4)?,
                margin: show_margin.then_some(margin),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Pièces dormantes et réapprovisionnement
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DormantRow {
    pub part_id: i64,
    pub reference: String,
    pub name: String,
    pub quantity: i64,
    /// Date de la dernière vente, ou `None` si la pièce n'a jamais été vendue.
    pub last_sale: Option<String>,
    /// Valeur immobilisée au prix d'achat ; absente sans `reports.financial`.
    pub stock_value: Option<i64>,
}

/// Pièces en stock qui n'ont pas été vendues depuis `days` jours.
pub fn dormant_parts(conn: &Connection, session: Option<i64>, days: i64) -> AppResult<Vec<DormantRow>> {
    let actor = session::authorize(conn, session, permissions::REPORTS_VIEW)?;
    if !(1..=3650).contains(&days) {
        return Err(AppError::Validation("Le nombre de jours doit être compris entre 1 et 3650.".into()));
    }
    let show_value = actor.has(permissions::REPORTS_FINANCIAL);
    let mut stmt = conn.prepare(
        "SELECT p.id, p.reference, p.name, p.quantity, p.quantity * p.purchase_price,
                (SELECT MAX(s.date) FROM sale_items i JOIN sales s ON s.id = i.sale_id
                 WHERE i.part_id = p.id AND s.status = 'valid') AS last_sale
         FROM parts p
         WHERE p.active = 1 AND p.quantity > 0
           AND (last_sale IS NULL OR date(last_sale, 'localtime') < date('now', 'localtime', ?1))
         ORDER BY last_sale IS NOT NULL, last_sale, p.reference LIMIT 2000",
    )?;
    let rows = stmt
        .query_map([format!("-{days} days")], |r| {
            let value: i64 = r.get(4)?;
            Ok(DormantRow {
                part_id: r.get(0)?,
                reference: r.get(1)?,
                name: r.get(2)?,
                quantity: r.get(3)?,
                last_sale: r.get(5)?,
                stock_value: show_value.then_some(value),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestockRow {
    pub part_id: i64,
    pub reference: String,
    pub name: String,
    pub brand_name: Option<String>,
    pub location: Option<String>,
    pub quantity: i64,
    pub min_stock: i64,
    /// Quantité manquante pour repasser au-dessus du seuil minimum.
    pub to_order: i64,
}

/// Liste de réapprovisionnement : pièces actives au seuil minimum ou en dessous.
pub fn restock_list(conn: &Connection, session: Option<i64>) -> AppResult<Vec<RestockRow>> {
    session::authorize_any(conn, session, &[permissions::REPORTS_VIEW, permissions::PARTS_VIEW])?;
    let mut stmt = conn.prepare(
        "SELECT p.id, p.reference, p.name, b.name, p.location, p.quantity, p.min_stock
         FROM parts p LEFT JOIN brands b ON b.id = p.brand_id
         WHERE p.active = 1 AND p.quantity <= p.min_stock
         ORDER BY p.quantity - p.min_stock, p.reference LIMIT 5000",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let (quantity, min_stock): (i64, i64) = (r.get(5)?, r.get(6)?);
            Ok(RestockRow {
                part_id: r.get(0)?,
                reference: r.get(1)?,
                name: r.get(2)?,
                brand_name: r.get(3)?,
                location: r.get(4)?,
                quantity,
                min_stock,
                to_order: min_stock - quantity + 1,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

/// Enregistre un tableau affiché à l'écran au format `csv`, `xlsx` ou `pdf`.
pub fn export_table(
    conn: &Connection,
    session: Option<i64>,
    path: &Path,
    format: &str,
    title: &str,
    subtitle: &str,
    headers: &[String],
    rows: &[Vec<Cell>],
) -> AppResult<()> {
    session::authorize(conn, session, permissions::DATA_EXPORT)?;
    if headers.is_empty() {
        return Err(AppError::Validation("Le tableau à exporter est vide.".into()));
    }
    let table = Table {
        title,
        subtitle,
        headers,
        rows,
        currency_decimals: settings::load(conn)?.currency_decimals as u32,
    };
    match format {
        "csv" => std::fs::write(path, table.to_csv()?)?,
        "pdf" => std::fs::write(path, table.to_pdf())?,
        "xlsx" => table.to_xlsx(path)?,
        other => return Err(AppError::Validation(format!("Format d'export inconnu : « {other} »."))),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn report_sales_by_period(
    state: State<'_, AppState>,
    from: String,
    to: String,
    group: String,
) -> AppResult<SalesReport> {
    let conn = state.conn()?;
    sales_by_period(&conn, state.session_user(), &from, &to, &group)
}

#[tauri::command]
pub fn report_sales_by_part(
    state: State<'_, AppState>,
    from: String,
    to: String,
    limit: Option<i64>,
) -> AppResult<Vec<PartSalesRow>> {
    let conn = state.conn()?;
    sales_by_part(&conn, state.session_user(), &from, &to, limit)
}

#[tauri::command]
pub fn report_dormant_parts(state: State<'_, AppState>, days: i64) -> AppResult<Vec<DormantRow>> {
    let conn = state.conn()?;
    dormant_parts(&conn, state.session_user(), days)
}

#[tauri::command]
pub fn report_restock_list(state: State<'_, AppState>) -> AppResult<Vec<RestockRow>> {
    let conn = state.conn()?;
    restock_list(&conn, state.session_user())
}

#[tauri::command]
pub fn export_table_file(
    state: State<'_, AppState>,
    path: String,
    format: String,
    title: String,
    subtitle: String,
    headers: Vec<String>,
    rows: Vec<Vec<Cell>>,
) -> AppResult<()> {
    let conn = state.conn()?;
    export_table(&conn, state.session_user(), Path::new(&path), &format, &title, &subtitle, &headers, &rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::sales::{self, SaleInput, SaleItemInput};
    use crate::commands::settings::Settings;
    use crate::services::vat::PriceMode;
    use crate::test_support::*;

    const FROM: &str = "2026-11-01";
    const TO: &str = "2026-11-30";

    struct Fixture {
        t: TestDb,
        plugs: i64,
        oil: i64,
    }

    /// Bougie : 10,000 HT à 19 %, achat 6,000. Huile : 20,000 HT à 7 %, achat 12,000.
    fn fixture() -> Fixture {
        let mut t = TestDb::new();
        settings::update(&mut t.conn, Some(t.owner), &Settings { price_mode: PriceMode::Ht, ..Settings::default() })
            .unwrap();
        let normal = t.add_rate("Normal", 19.0);
        let reduced = t.add_rate("Réduit", 7.0);
        let plugs = t.add_part("BG", "Bougie", normal, 100, 10_000, 6_000);
        let oil = t.add_part("HU", "Huile", reduced, 100, 20_000, 12_000);
        Fixture { t, plugs, oil }
    }

    /// Enregistre une vente à une date donnée (midi UTC).
    fn sell(f: &mut Fixture, day: &str, items: &[(i64, i64)], discount: f64) -> i64 {
        let id = sales::create(
            &mut f.t.conn,
            Some(f.t.owner),
            &SaleInput {
                items: items.iter().map(|&(part_id, quantity)| SaleItemInput { part_id, quantity }).collect(),
                discount_percent: discount,
                payment_method: "cash".into(),
                buyer_label: None,
            },
        )
        .unwrap();
        f.t.conn
            .execute("UPDATE sales SET date = ?2 WHERE id = ?1", rusqlite::params![id, format!("{day}T12:00:00Z")])
            .unwrap();
        id
    }

    /// Validation de l'étape 8 : les chiffres des rapports sont cohérents avec les ventes saisies.
    #[test]
    fn report_totals_match_the_recorded_sales() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let (plugs, oil) = (f.plugs, f.oil);
        sell(&mut f, "2026-11-10", &[(plugs, 2), (oil, 1)], 0.0); // HT 40,000 ; TVA 5,200
        sell(&mut f, "2026-11-10", &[(plugs, 1)], 10.0); // HT 9,000 ; TVA 1,710
        sell(&mut f, "2026-11-20", &[(oil, 3)], 0.0); // HT 60,000 ; TVA 4,200
        sell(&mut f, "2026-12-05", &[(plugs, 5)], 0.0); // hors période

        let report = sales_by_period(&f.t.conn, owner, FROM, TO, "day").unwrap();
        assert_eq!(report.rows.len(), 2);
        assert_eq!(
            report.rows[0],
            PeriodRow {
                period: "2026-11-10".into(),
                sale_count: 2,
                quantity: 4,
                total_ht: 49_000,
                total_vat: 6_910,
                total_ttc: 55_910,
                // 49,000 − (3 bougies × 6,000 + 1 huile × 12,000)
                margin: Some(19_000),
            }
        );
        assert_eq!(report.rows[1].total_ht, 60_000);
        assert_eq!(report.rows[1].margin, Some(60_000 - 3 * 12_000));

        // Les totaux du rapport sont exactement ceux des factures de la période.
        let (ht, vat, ttc): (i64, i64, i64) = f
            .t
            .conn
            .query_row(
                "SELECT SUM(total_ht), SUM(total_vat), SUM(total_ttc) FROM sales WHERE date < '2026-12-01'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((report.totals.total_ht, report.totals.total_vat, report.totals.total_ttc), (ht, vat, ttc));
        assert_eq!((report.totals.sale_count, report.totals.quantity), (3, 7));
        assert_eq!(report.totals.margin, Some(19_000 + 24_000));
    }

    #[test]
    fn sales_can_be_grouped_by_week_and_month() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let plugs = f.plugs;
        sell(&mut f, "2026-10-28", &[(plugs, 1)], 0.0);
        sell(&mut f, "2026-11-02", &[(plugs, 1)], 0.0);
        sell(&mut f, "2026-11-04", &[(plugs, 1)], 0.0);
        sell(&mut f, "2026-11-25", &[(plugs, 1)], 0.0);

        let months = sales_by_period(&f.t.conn, owner, "2026-10-01", TO, "month").unwrap();
        let labels: Vec<(&str, i64)> = months.rows.iter().map(|r| (r.period.as_str(), r.sale_count)).collect();
        assert_eq!(labels, vec![("2026-10", 1), ("2026-11", 3)]);

        let weeks = sales_by_period(&f.t.conn, owner, "2026-10-01", TO, "week").unwrap();
        assert_eq!(weeks.rows.len(), 3);
        assert_eq!(weeks.rows[1].sale_count, 2, "les 2 et 4 novembre sont dans la même semaine");
        assert!(weeks.rows[0].period.starts_with("2026-S"));

        assert!(sales_by_period(&f.t.conn, owner, FROM, TO, "year").is_err());
        assert!(sales_by_period(&f.t.conn, owner, TO, FROM, "day").is_err(), "dates inversées");
        assert!(sales_by_period(&f.t.conn, owner, "novembre", TO, "day").is_err());
    }

    #[test]
    fn cancelled_sales_and_returns_are_deducted() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let (plugs, oil) = (f.plugs, f.oil);
        let kept = sell(&mut f, "2026-11-10", &[(plugs, 4), (oil, 1)], 0.0);
        let cancelled = sell(&mut f, "2026-11-11", &[(oil, 2)], 0.0);
        sales::cancel(&mut f.t.conn, owner, cancelled).unwrap();
        // 1 bougie sur 4 est retournée.
        sales::return_part(&mut f.t.conn, owner, kept, plugs, 1, None).unwrap();

        let report = sales_by_period(&f.t.conn, owner, FROM, TO, "day").unwrap();
        assert_eq!(report.rows.len(), 1, "la vente annulée n'apparaît pas");
        let row = &report.rows[0];
        // 3 bougies × 10,000 + 1 huile × 20,000
        assert_eq!((row.sale_count, row.quantity, row.total_ht), (1, 4, 50_000));
        assert_eq!(row.total_vat, 5_700 + 1_400);
        assert_eq!(row.margin, Some(50_000 - (3 * 6_000 + 12_000)));

        let parts = sales_by_part(&f.t.conn, owner, FROM, TO, None).unwrap();
        let plug_row = parts.iter().find(|p| p.reference == "BG").unwrap();
        assert_eq!((plug_row.quantity, plug_row.total_ht, plug_row.margin), (3, 30_000, Some(12_000)));

        // Une ligne entièrement retournée disparaît du classement.
        sales::return_part(&mut f.t.conn, owner, kept, oil, 1, None).unwrap();
        let parts = sales_by_part(&f.t.conn, owner, FROM, TO, None).unwrap();
        assert_eq!(parts.len(), 1);
    }

    #[test]
    fn best_sellers_are_ranked_and_margins_use_the_cost_at_sale_time() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let (plugs, oil) = (f.plugs, f.oil);
        sell(&mut f, "2026-11-10", &[(plugs, 5), (oil, 2)], 0.0);
        // Le prix d'achat change après la vente : la marge déjà calculée ne doit pas bouger.
        f.t.conn.execute("UPDATE parts SET purchase_price = 9999", []).unwrap();
        sell(&mut f, "2026-11-12", &[(plugs, 1)], 0.0);

        let parts = sales_by_part(&f.t.conn, owner, FROM, TO, None).unwrap();
        let ranking: Vec<(&str, i64)> = parts.iter().map(|p| (p.reference.as_str(), p.quantity)).collect();
        assert_eq!(ranking, vec![("BG", 6), ("HU", 2)]);
        // 5 × (10,000 − 6,000) + 1 × (10,000 − 9,999)
        assert_eq!(parts[0].margin, Some(20_001));
        assert_eq!(sales_by_part(&f.t.conn, owner, FROM, TO, Some(1)).unwrap().len(), 1);
    }

    /// Critère d'acceptation : sans la permission, ni marges ni rapports financiers.
    #[test]
    fn margins_and_reports_respect_permissions() {
        let mut f = fixture();
        let plugs = f.plugs;
        sell(&mut f, "2026-11-10", &[(plugs, 2)], 0.0);
        let vendeur = Some(f.t.add_user("vendeur1", "Vendeur"));

        // Le Vendeur par défaut n'a pas reports.view : tout est refusé.
        assert!(matches!(sales_by_period(&f.t.conn, vendeur, FROM, TO, "day"), Err(AppError::Forbidden(_))));
        assert!(matches!(sales_by_part(&f.t.conn, vendeur, FROM, TO, None), Err(AppError::Forbidden(_))));
        assert!(matches!(dormant_parts(&f.t.conn, vendeur, 90), Err(AppError::Forbidden(_))));
        assert!(sales_by_period(&f.t.conn, None, FROM, TO, "day").is_err());

        // Avec reports.view mais sans reports.financial : chiffres de ventes, sans marge ni valeur.
        f.t.conn
            .execute(
                "INSERT INTO profile_permissions (profile_id, permission)
                 SELECT id, 'reports.view' FROM profiles WHERE name = 'Vendeur'",
                [],
            )
            .unwrap();
        let report = sales_by_period(&f.t.conn, vendeur, FROM, TO, "day").unwrap();
        assert_eq!(report.rows[0].total_ht, 20_000);
        assert_eq!(report.rows[0].margin, None);
        assert_eq!(report.totals.margin, None);
        assert!(sales_by_part(&f.t.conn, vendeur, FROM, TO, None).unwrap().iter().all(|p| p.margin.is_none()));
        assert!(dormant_parts(&f.t.conn, vendeur, 90).unwrap().iter().all(|p| p.stock_value.is_none()));
    }

    #[test]
    fn dormant_parts_are_those_in_stock_without_recent_sales() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let rate = f.t.add_rate("Autre", 0.0);
        let never = f.t.add_part("JAMAIS", "Jamais vendue", rate, 4, 5_000, 2_000);
        f.t.add_part("VIDE", "Sans stock", rate, 0, 5_000, 2_000);
        let (plugs, oil) = (f.plugs, f.oil);
        // Bougie vendue il y a longtemps, huile vendue aujourd'hui.
        sell(&mut f, "2025-01-15", &[(plugs, 1)], 0.0);
        let recent = sales::create(
            &mut f.t.conn,
            owner,
            &SaleInput { items: vec![SaleItemInput { part_id: oil, quantity: 1 }], discount_percent: 0.0, payment_method: "cash".into(), buyer_label: None },
        )
        .unwrap();
        assert!(recent > 0);

        let dormant = dormant_parts(&f.t.conn, owner, 90).unwrap();
        let refs: Vec<&str> = dormant.iter().map(|d| d.reference.as_str()).collect();
        assert_eq!(refs, vec!["JAMAIS", "BG"], "jamais vendue d'abord, puis la plus ancienne vente");
        assert_eq!(dormant[0].part_id, never);
        assert_eq!(dormant[0].last_sale, None);
        assert_eq!(dormant[0].stock_value, Some(4 * 2_000));
        assert!(dormant[1].last_sale.as_deref().unwrap().starts_with("2025-01-15"));
        assert!(dormant_parts(&f.t.conn, owner, 0).is_err());
    }

    #[test]
    fn restock_list_shows_parts_at_or_below_their_threshold() {
        let f = fixture();
        let rate = f.t.add_rate("Autre", 0.0);
        f.t.add_part("RUPTURE", "En rupture", rate, 0, 0, 0);
        f.t.add_part("FAIBLE", "Stock faible", rate, 2, 0, 0);
        f.t.add_part("SEUIL", "Au seuil", rate, 5, 0, 0);
        let hidden = f.t.add_part("OFF", "Désactivée", rate, 0, 0, 0);
        f.t.conn.execute("UPDATE parts SET min_stock = 5", []).unwrap();
        f.t.conn.execute("UPDATE parts SET active = 0 WHERE id = ?1", [hidden]).unwrap();

        let vendeur = Some(f.t.add_user("vendeur1", "Vendeur"));
        let list = restock_list(&f.t.conn, vendeur).unwrap();
        let rows: Vec<(&str, i64, i64)> = list.iter().map(|r| (r.reference.as_str(), r.quantity, r.to_order)).collect();
        assert_eq!(rows, vec![("RUPTURE", 0, 6), ("FAIBLE", 2, 4), ("SEUIL", 5, 1)]);
        assert!(restock_list(&f.t.conn, None).is_err());
    }

    #[test]
    fn export_needs_data_export_and_writes_the_three_formats() {
        let f = fixture();
        let dir = tempfile::tempdir().unwrap();
        let headers = vec!["Jour".to_string(), "Total HT".to_string()];
        let rows = vec![vec![Cell::Text("2026-11-10".into()), Cell::Money { money: 49_000 }]];
        let export = |session: Option<i64>, name: &str, format: &str| {
            export_table(&f.t.conn, session, &dir.path().join(name), format, "Ventes", "Novembre", &headers, &rows)
        };

        // Le Vendeur par défaut n'a pas data.export.
        let vendeur = Some(f.t.add_user("vendeur1", "Vendeur"));
        assert!(matches!(export(vendeur, "refus.csv", "csv"), Err(AppError::Forbidden(_))));
        assert!(!dir.path().join("refus.csv").exists());

        let owner = Some(f.t.owner);
        export(owner, "ventes.csv", "csv").unwrap();
        export(owner, "ventes.xlsx", "xlsx").unwrap();
        export(owner, "ventes.pdf", "pdf").unwrap();
        let csv = std::fs::read_to_string(dir.path().join("ventes.csv")).unwrap();
        assert!(csv.contains("2026-11-10;49,000"));
        assert!(std::fs::read(dir.path().join("ventes.pdf")).unwrap().starts_with(b"%PDF"));
        assert!(std::fs::metadata(dir.path().join("ventes.xlsx")).unwrap().len() > 1_000);
        assert!(export(owner, "ventes.doc", "doc").is_err());
    }
}
