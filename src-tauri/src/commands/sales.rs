//! Ventes, retours et annulations (section 4.4), factures (section 14.2).
//!
//! Une vente est enregistrée dans une transaction unique : numéro de facture,
//! vente, lignes, diminution du stock et un mouvement de stock par ligne. Le
//! taux de TVA et le prix d'achat sont copiés dans chaque ligne : les factures
//! et les marges passées ne changent donc jamais.
//!
//! Aucune fiche client n'existe : seul le texte libre `buyer_label` est conservé.
//!
//! Permissions : `sales.create` (vendre), `sales.discount` (remise, dans la
//! limite du profil), `sales.return` (retour), `sales.cancel` (annulation).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::{activity, settings, store};
use crate::auth::permissions;
use crate::auth::session::{self, CurrentUser};
use crate::error::{AppError, AppResult};
use crate::services::invoice::{self, InvoiceData, InvoiceLine};
use crate::services::vat::{self, percent_to_hundredths, round_percent, LineInput, Totals, VatSummary};
use crate::state::AppState;

const PAGE_SIZE: i64 = 50;
const MAX_BUYER_LABEL: usize = 120;

/// Modes de paiement : code enregistré, libellé affiché.
pub const PAYMENT_METHODS: &[(&str, &str)] =
    &[("cash", "Espèces"), ("card", "Carte"), ("cheque", "Chèque"), ("other", "Autre")];

pub fn payment_label(code: &str) -> &str {
    PAYMENT_METHODS.iter().find(|(c, _)| *c == code).map_or(code, |(_, label)| label)
}

/// Permissions qui donnent accès à l'historique des ventes.
const VIEW_PERMISSIONS: &[&str] = &[
    permissions::SALES_CREATE,
    permissions::SALES_RETURN,
    permissions::SALES_CANCEL,
    permissions::REPORTS_VIEW,
];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleItemInput {
    pub part_id: i64,
    pub quantity: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleInput {
    pub items: Vec<SaleItemInput>,
    #[serde(default)]
    pub discount_percent: f64,
    pub payment_method: String,
    /// Texte libre facultatif « nom sur la facture ». Aucune fiche client.
    pub buyer_label: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewLine {
    pub part_id: i64,
    pub reference: String,
    pub name: String,
    pub quantity: i64,
    /// Prix unitaire tel que saisi dans la fiche (HT ou TTC selon le réglage).
    pub unit_price: i64,
    pub vat_rate_percent: f64,
    pub total_ht: i64,
    pub vat: i64,
    pub total_ttc: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalePreview {
    pub lines: Vec<PreviewLine>,
    pub total_ht: i64,
    pub total_vat: i64,
    pub total_ttc: i64,
    pub vat_by_rate: Vec<VatSummary>,
}

struct ComputedLine {
    part_id: i64,
    reference: String,
    name: String,
    quantity: i64,
    unit_price: i64,
    unit_price_ht: i64,
    purchase_price: i64,
}

pub(super) struct Computed {
    lines: Vec<ComputedLine>,
    totals: Totals,
    discount_percent: f64,
    buyer_label: Option<String>,
}

/// Valide une vente et calcule ses montants, sans rien enregistrer.
///
/// `held` : prix convenus (vente, achat) par pièce d'une facture ouverte. Ces
/// pièces sont déjà sorties du stock : ni le stock ni l'état ne sont revérifiés.
pub(super) fn compute(
    conn: &Connection,
    actor: &CurrentUser,
    input: &SaleInput,
    held: Option<&HashMap<i64, (i64, i64)>>,
) -> AppResult<Computed> {
    if input.items.is_empty() {
        return Err(AppError::Validation("Ajoutez au moins une pièce à la vente.".into()));
    }
    if !input.discount_percent.is_finite() || !(0.0..=100.0).contains(&input.discount_percent) {
        return Err(AppError::Validation("La remise doit être comprise entre 0 et 100 %.".into()));
    }
    let discount_percent = round_percent(input.discount_percent);
    if discount_percent > 0.0 {
        actor.require(permissions::SALES_DISCOUNT)?;
        if percent_to_hundredths(discount_percent) > percent_to_hundredths(actor.max_discount_percent) {
            return Err(AppError::Forbidden(format!(
                "Remise refusée : votre profil « {} » autorise {} au maximum.",
                actor.profile_name,
                invoice::format_percent(actor.max_discount_percent)
            )));
        }
    }
    if !PAYMENT_METHODS.iter().any(|(code, _)| *code == input.payment_method) {
        return Err(AppError::Validation("Mode de paiement inconnu.".into()));
    }
    let buyer_label = input
        .buyer_label
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .map(str::to_string);
    if buyer_label.as_ref().is_some_and(|b| b.chars().count() > MAX_BUYER_LABEL) {
        return Err(AppError::Validation(format!(
            "Le nom sur la facture doit contenir {MAX_BUYER_LABEL} caractères au plus."
        )));
    }

    // Une même pièce saisie deux fois ne forme qu'une ligne.
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for item in &input.items {
        if item.quantity <= 0 {
            return Err(AppError::Validation("Chaque quantité doit être supérieure à zéro.".into()));
        }
        match merged.iter_mut().find(|(part_id, _)| *part_id == item.part_id) {
            Some((_, quantity)) => *quantity += item.quantity,
            None => merged.push((item.part_id, item.quantity)),
        }
    }

    let settings = settings::load(conn)?;
    let mut lines = Vec::with_capacity(merged.len());
    let mut inputs = Vec::with_capacity(merged.len());
    for (part_id, quantity) in merged {
        let part: Option<(String, String, i64, i64, i64, i64, f64)> = conn
            .query_row(
                "SELECT p.reference, p.name, p.sell_price, p.purchase_price, p.quantity, p.active, v.rate_percent
                 FROM parts p JOIN vat_rates v ON v.id = p.vat_rate_id WHERE p.id = ?1",
                [part_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        let Some((reference, name, sell_price, purchase_price, in_stock, active, rate)) = part else {
            return Err(AppError::Validation("Une pièce de la vente est introuvable.".into()));
        };
        let agreed = held.and_then(|h| h.get(&part_id)).copied();
        let (sell_price, purchase_price) = agreed.unwrap_or((sell_price, purchase_price));
        if agreed.is_none() && active == 0 {
            return Err(AppError::Validation(format!("La pièce « {reference} » est désactivée.")));
        }
        // Contrôle du stock disponible : une vente ne rend jamais le stock négatif.
        if agreed.is_none() && quantity > in_stock {
            return Err(AppError::Validation(format!(
                "Stock insuffisant pour « {reference} » ({name}) : {} disponible(s), {quantity} demandé(s).",
                in_stock.max(0)
            )));
        }
        let (unit_price_ht, _, _) =
            vat::split_amount(sell_price, rate, settings.price_mode, settings.vat_enabled);
        inputs.push(LineInput { unit_price: sell_price, quantity, vat_rate_percent: rate });
        lines.push(ComputedLine {
            part_id,
            reference,
            name,
            quantity,
            unit_price: sell_price,
            unit_price_ht,
            purchase_price,
        });
    }
    let totals = vat::compute_totals(&inputs, discount_percent, settings.price_mode, settings.vat_enabled);
    Ok(Computed { lines, totals, discount_percent, buyer_label })
}

/// Calcule les montants d'un panier, pour l'écran de caisse.
pub fn preview(conn: &Connection, session: Option<i64>, input: &SaleInput) -> AppResult<SalePreview> {
    let actor = session::authorize(conn, session, permissions::SALES_CREATE)?;
    Ok(to_preview(compute(conn, &actor, input, None)?))
}

pub(super) fn to_preview(computed: Computed) -> SalePreview {
    SalePreview {
        lines: computed
            .lines
            .iter()
            .zip(&computed.totals.lines)
            .map(|(line, totals)| PreviewLine {
                part_id: line.part_id,
                reference: line.reference.clone(),
                name: line.name.clone(),
                quantity: line.quantity,
                unit_price: line.unit_price,
                vat_rate_percent: totals.vat_rate_percent,
                total_ht: totals.ht,
                vat: totals.vat,
                total_ttc: totals.ttc,
            })
            .collect(),
        total_ht: computed.totals.total_ht,
        total_vat: computed.totals.total_vat,
        total_ttc: computed.totals.total_ttc,
        vat_by_rate: computed.totals.vat_by_rate,
    }
}

/// Enregistre une vente. Renvoie son identifiant.
pub fn create(conn: &mut Connection, session: Option<i64>, input: &SaleInput) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::SALES_CREATE)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Le calcul est fait dans la transaction : le stock lu est celui qui sera modifié.
    let computed = compute(&tx, &actor, input, None)?;
    let sale_id = record(&tx, &actor, &computed, &input.payment_method, true)?;
    tx.commit()?;
    Ok(sale_id)
}

/// Écrit une vente calculée par `compute`. `move_stock` est faux pour une
/// facture ouverte, dont les pièces sont déjà sorties du stock.
pub(super) fn record(
    tx: &Transaction,
    actor: &CurrentUser,
    computed: &Computed,
    payment_method: &str,
    move_stock: bool,
) -> AppResult<i64> {
    let invoice_number = store::next_invoice_number(tx)?;

    tx.execute(
        "INSERT INTO sales (invoice_number, date, total_ht, total_vat, total_ttc, discount_percent,
                            payment_method, buyer_label, user_id)
         VALUES (?1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            invoice_number,
            computed.totals.total_ht,
            computed.totals.total_vat,
            computed.totals.total_ttc,
            computed.discount_percent,
            payment_method,
            computed.buyer_label,
            actor.id,
        ],
    )?;
    let sale_id = tx.last_insert_rowid();

    for (line, totals) in computed.lines.iter().zip(&computed.totals.lines) {
        tx.execute(
            "INSERT INTO sale_items (sale_id, part_id, quantity, unit_price_ht, vat_rate_percent,
                                     vat_amount, unit_purchase_price, total_ht)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                sale_id,
                line.part_id,
                line.quantity,
                line.unit_price_ht,
                totals.vat_rate_percent,
                totals.vat,
                line.purchase_price,
                totals.ht,
            ],
        )?;
        if !move_stock {
            continue;
        }
        tx.execute(
            "UPDATE parts SET quantity = quantity - ?2 WHERE id = ?1",
            [line.part_id, line.quantity],
        )?;
        tx.execute(
            "INSERT INTO stock_movements (part_id, type, quantity, date, reason, ref_id, user_id)
             VALUES (?1, 'sale', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4, ?5)",
            rusqlite::params![line.part_id, -line.quantity, format!("Vente {invoice_number}"), sale_id, actor.id],
        )?;
    }
    Ok(sale_id)
}

// ---------------------------------------------------------------------------
// Consultation
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleSummary {
    pub id: i64,
    pub invoice_number: String,
    pub date: String,
    pub total_ttc: i64,
    pub payment_method: String,
    pub buyer_label: Option<String>,
    /// `valid` ou `cancelled`.
    pub status: String,
    pub username: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalePage {
    pub items: Vec<SaleSummary>,
    pub total: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleItem {
    pub part_id: i64,
    pub reference: String,
    pub name: String,
    pub quantity: i64,
    /// Prix unitaire hors taxes, avant remise.
    pub unit_price_ht: i64,
    /// Prix de vente unitaire, avant remise (celui de la facture).
    pub unit_price_ttc: i64,
    pub vat_rate_percent: f64,
    pub vat_amount: i64,
    /// Total hors taxes de la ligne, remise déduite.
    pub total_ht: i64,
    pub total_ttc: i64,
    pub returned_quantity: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleReturn {
    pub id: i64,
    pub date: String,
    pub reference: String,
    pub name: String,
    pub quantity: i64,
    pub reason: Option<String>,
    pub username: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleDetail {
    pub id: i64,
    pub invoice_number: String,
    pub date: String,
    pub total_ht: i64,
    pub total_vat: i64,
    pub total_ttc: i64,
    pub discount_percent: f64,
    pub payment_method: String,
    pub payment_label: String,
    pub buyer_label: Option<String>,
    pub status: String,
    pub username: String,
    pub items: Vec<SaleItem>,
    /// Détail de la TVA par taux ; vide si la facture ne porte pas de TVA.
    pub vat_by_rate: Vec<VatSummary>,
    pub returns: Vec<SaleReturn>,
}

/// Historique des ventes, de la plus récente à la plus ancienne. `from` et
/// `to` sont des jours `AAAA-MM-JJ` en heure locale.
pub fn list(
    conn: &Connection,
    session: Option<i64>,
    search: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
    page: Option<i64>,
) -> AppResult<SalePage> {
    session::authorize_any(conn, session, VIEW_PERMISSIONS)?;
    let pattern = search.map(str::trim).filter(|s| !s.is_empty()).map(|s| format!("%{s}%"));
    let from = from.map(str::trim).filter(|s| !s.is_empty());
    let to = to.map(str::trim).filter(|s| !s.is_empty());
    const WHERE: &str = "WHERE (?1 IS NULL OR s.invoice_number LIKE ?1 OR s.buyer_label LIKE ?1)
           AND (?2 IS NULL OR date(s.date, 'localtime') >= ?2)
           AND (?3 IS NULL OR date(s.date, 'localtime') <= ?3)";

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM sales s {WHERE}"),
        rusqlite::params![pattern, from, to],
        |r| r.get(0),
    )?;
    let offset = (page.unwrap_or(1).max(1) - 1) * PAGE_SIZE;
    let mut stmt = conn.prepare(&format!(
        "SELECT s.id, s.invoice_number, s.date, s.total_ttc, s.payment_method, s.buyer_label, s.status, u.username
         FROM sales s JOIN users u ON u.id = s.user_id {WHERE}
         ORDER BY s.id DESC LIMIT ?4 OFFSET ?5"
    ))?;
    let items = stmt
        .query_map(rusqlite::params![pattern, from, to, PAGE_SIZE, offset], |r| {
            Ok(SaleSummary {
                id: r.get(0)?,
                invoice_number: r.get(1)?,
                date: r.get(2)?,
                total_ttc: r.get(3)?,
                payment_method: r.get(4)?,
                buyer_label: r.get(5)?,
                status: r.get(6)?,
                username: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(SalePage { items, total })
}

/// Prix de vente unitaire avant remise, retrouvé à partir du total de la ligne :
/// plus exact que le prix HT arrondi auquel on rajouterait la TVA.
fn unit_price_ttc(total_ttc: i64, quantity: i64, discount_percent: f64, unit_price_ht: i64, vat_rate: f64) -> i64 {
    if discount_percent >= 100.0 {
        return (unit_price_ht as f64 * (1.0 + vat_rate / 100.0)).round() as i64;
    }
    (total_ttc as f64 / (quantity as f64 * (1.0 - discount_percent / 100.0))).round() as i64
}

/// Charge une vente complète. Usage interne : permission vérifiée par l'appelant.
fn load_detail(conn: &Connection, id: i64) -> AppResult<SaleDetail> {
    let mut sale = conn
        .query_row(
            "SELECT s.id, s.invoice_number, s.date, s.total_ht, s.total_vat, s.total_ttc, s.discount_percent,
                    s.payment_method, s.buyer_label, s.status, u.username
             FROM sales s JOIN users u ON u.id = s.user_id WHERE s.id = ?1",
            [id],
            |r| {
                let payment_method: String = r.get(7)?;
                Ok(SaleDetail {
                    id: r.get(0)?,
                    invoice_number: r.get(1)?,
                    date: r.get(2)?,
                    total_ht: r.get(3)?,
                    total_vat: r.get(4)?,
                    total_ttc: r.get(5)?,
                    discount_percent: r.get(6)?,
                    payment_label: payment_label(&payment_method).to_string(),
                    payment_method,
                    buyer_label: r.get(8)?,
                    status: r.get(9)?,
                    username: r.get(10)?,
                    items: Vec::new(),
                    vat_by_rate: Vec::new(),
                    returns: Vec::new(),
                })
            },
        )
        .optional()?
        .ok_or_else(|| AppError::Validation("Vente introuvable.".into()))?;

    let mut stmt = conn.prepare(
        "SELECT i.part_id, p.reference, p.name, i.quantity, i.unit_price_ht, i.vat_rate_percent,
                i.vat_amount, i.total_ht,
                (SELECT COALESCE(SUM(r.quantity), 0) FROM returns r WHERE r.sale_id = i.sale_id AND r.part_id = i.part_id)
         FROM sale_items i JOIN parts p ON p.id = i.part_id WHERE i.sale_id = ?1 ORDER BY i.id",
    )?;
    let discount_percent = sale.discount_percent;
    sale.items = stmt
        .query_map([id], |r| {
            let (vat_amount, total_ht): (i64, i64) = (r.get(6)?, r.get(7)?);
            Ok(SaleItem {
                part_id: r.get(0)?,
                reference: r.get(1)?,
                name: r.get(2)?,
                quantity: r.get(3)?,
                unit_price_ht: r.get(4)?,
                unit_price_ttc: unit_price_ttc(total_ht + vat_amount, r.get(3)?, discount_percent, r.get(4)?, r.get(5)?),
                vat_rate_percent: r.get(5)?,
                vat_amount,
                total_ht,
                total_ttc: total_ht + vat_amount,
                returned_quantity: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    // La facture porte un détail de TVA si elle a été émise avec de la TVA, ou
    // si le magasin est assujetti (cas d'une vente de pièces toutes à 0 %).
    let has_vat = sale.items.iter().any(|i| i.vat_rate_percent > 0.0);
    if has_vat || settings::load(conn)?.vat_enabled {
        let mut by_rate: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
        for item in &sale.items {
            let entry = by_rate.entry(percent_to_hundredths(item.vat_rate_percent)).or_default();
            entry.0 += item.total_ht;
            entry.1 += item.vat_amount;
        }
        sale.vat_by_rate = by_rate
            .into_iter()
            .map(|(rate, (base_ht, vat))| VatSummary { rate_percent: rate as f64 / 100.0, base_ht, vat })
            .collect();
    }

    let mut stmt = conn.prepare(
        "SELECT r.id, r.date, p.reference, p.name, r.quantity, r.reason, u.username
         FROM returns r JOIN parts p ON p.id = r.part_id JOIN users u ON u.id = r.user_id
         WHERE r.sale_id = ?1 ORDER BY r.id",
    )?;
    sale.returns = stmt
        .query_map([id], |r| {
            Ok(SaleReturn {
                id: r.get(0)?,
                date: r.get(1)?,
                reference: r.get(2)?,
                name: r.get(3)?,
                quantity: r.get(4)?,
                reason: r.get(5)?,
                username: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(sale)
}

pub fn get(conn: &Connection, session: Option<i64>, id: i64) -> AppResult<SaleDetail> {
    session::authorize_any(conn, session, VIEW_PERMISSIONS)?;
    load_detail(conn, id)
}

// ---------------------------------------------------------------------------
// Retours et annulations
// ---------------------------------------------------------------------------

/// Enregistre le retour d'une pièce vendue : remise en stock et trace.
pub fn return_part(
    conn: &mut Connection,
    session: Option<i64>,
    sale_id: i64,
    part_id: i64,
    quantity: i64,
    reason: Option<&str>,
) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::SALES_RETURN)?;
    if quantity <= 0 {
        return Err(AppError::Validation("La quantité retournée doit être supérieure à zéro.".into()));
    }
    let reason = reason.map(str::trim).filter(|r| !r.is_empty());

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let sale = load_detail(&tx, sale_id)?;
    if sale.status != "valid" {
        return Err(AppError::Validation("Cette vente est annulée : aucun retour possible.".into()));
    }
    let Some(item) = sale.items.iter().find(|i| i.part_id == part_id) else {
        return Err(AppError::Validation("Cette pièce ne fait pas partie de la vente.".into()));
    };
    let remaining = item.quantity - item.returned_quantity;
    if quantity > remaining {
        return Err(AppError::Validation(format!(
            "Retour refusé pour « {} » : {remaining} pièce(s) encore retournable(s) sur {} vendue(s).",
            item.reference, item.quantity
        )));
    }

    tx.execute(
        "INSERT INTO returns (sale_id, part_id, quantity, date, reason, user_id)
         VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?4, ?5)",
        rusqlite::params![sale_id, part_id, quantity, reason, actor.id],
    )?;
    let return_id = tx.last_insert_rowid();
    tx.execute("UPDATE parts SET quantity = quantity + ?2 WHERE id = ?1", [part_id, quantity])?;
    let movement_reason = match reason {
        Some(reason) => format!("Retour sur la vente {} : {reason}", sale.invoice_number),
        None => format!("Retour sur la vente {}", sale.invoice_number),
    };
    tx.execute(
        "INSERT INTO stock_movements (part_id, type, quantity, date, reason, ref_id, user_id)
         VALUES (?1, 'return', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4, ?5)",
        rusqlite::params![part_id, quantity, movement_reason, return_id, actor.id],
    )?;
    activity::record(
        &tx,
        Some(actor.id),
        "sale.return",
        &format!(
            "Retour de {quantity} « {} » sur la vente {}{}",
            item.reference,
            sale.invoice_number,
            reason.map(|r| format!(" ; motif : {r}")).unwrap_or_default()
        ),
    )?;
    tx.commit()?;
    Ok(return_id)
}

/// Annule une vente : les pièces non encore retournées reviennent en stock.
/// La vente reste dans l'historique avec l'état « annulée » et garde son numéro.
pub fn cancel(conn: &mut Connection, session: Option<i64>, id: i64) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::SALES_CANCEL)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let sale = load_detail(&tx, id)?;
    if sale.status != "valid" {
        return Err(AppError::Validation("Cette vente est déjà annulée.".into()));
    }
    for item in &sale.items {
        let back = item.quantity - item.returned_quantity;
        if back <= 0 {
            continue;
        }
        tx.execute("UPDATE parts SET quantity = quantity + ?2 WHERE id = ?1", [item.part_id, back])?;
        tx.execute(
            "INSERT INTO stock_movements (part_id, type, quantity, date, reason, ref_id, user_id)
             VALUES (?1, 'sale', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4, ?5)",
            rusqlite::params![
                item.part_id,
                back,
                format!("Annulation de la vente {}", sale.invoice_number),
                id,
                actor.id
            ],
        )?;
    }
    tx.execute("UPDATE sales SET status = 'cancelled' WHERE id = ?1", [id])?;
    activity::record(
        &tx,
        Some(actor.id),
        "sale.cancelled",
        &format!(
            "Vente {} annulée (total TTC {} en plus petite unité)",
            sale.invoice_number, sale.total_ttc
        ),
    )?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Facture PDF
// ---------------------------------------------------------------------------

/// Produit la facture PDF d'une vente.
pub fn invoice_pdf(conn: &Connection, session: Option<i64>, id: i64) -> AppResult<Vec<u8>> {
    session::authorize_any(conn, session, VIEW_PERMISSIONS)?;
    let sale = load_detail(conn, id)?;
    let store = store::load(conn)?;
    let settings = settings::load(conn)?;
    let date: String = conn.query_row(
        "SELECT strftime('%d/%m/%Y %H:%M', ?1, 'localtime')",
        [&sale.date],
        |r| r.get(0),
    )?;
    let data = InvoiceData {
        store_name: if store.name.is_empty() { "NoomenCycle".into() } else { store.name },
        store_address: store.address,
        store_phone: store.phone,
        invoice_number: sale.invoice_number,
        date,
        buyer_label: sale.buyer_label,
        seller: sale.username,
        payment_method: sale.payment_label,
        discount_percent: sale.discount_percent,
        cancelled: sale.status != "valid",
        lines: sale
            .items
            .iter()
            .map(|item| InvoiceLine {
                reference: item.reference.clone(),
                name: item.name.clone(),
                quantity: item.quantity,
                unit_price: item.unit_price_ttc,
                total: item.total_ttc,
            })
            .collect(),
        total: sale.total_ttc,
        currency_symbol: settings.currency_symbol,
        currency_decimals: settings.currency_decimals as u32,
    };
    Ok(invoice::render(&data))
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn preview_sale(state: State<'_, AppState>, input: SaleInput) -> AppResult<SalePreview> {
    let conn = state.conn()?;
    preview(&conn, state.session_user(), &input)
}

#[tauri::command]
pub fn create_sale(state: State<'_, AppState>, input: SaleInput) -> AppResult<i64> {
    let mut conn = state.conn()?;
    create(&mut conn, state.session_user(), &input)
}

#[tauri::command]
pub fn list_sales(
    state: State<'_, AppState>,
    search: Option<String>,
    from: Option<String>,
    to: Option<String>,
    page: Option<i64>,
) -> AppResult<SalePage> {
    let conn = state.conn()?;
    list(&conn, state.session_user(), search.as_deref(), from.as_deref(), to.as_deref(), page)
}

#[tauri::command]
pub fn get_sale(state: State<'_, AppState>, id: i64) -> AppResult<SaleDetail> {
    let conn = state.conn()?;
    get(&conn, state.session_user(), id)
}

#[tauri::command]
pub fn return_sale_part(
    state: State<'_, AppState>,
    sale_id: i64,
    part_id: i64,
    quantity: i64,
    reason: Option<String>,
) -> AppResult<i64> {
    let mut conn = state.conn()?;
    return_part(&mut conn, state.session_user(), sale_id, part_id, quantity, reason.as_deref())
}

#[tauri::command]
pub fn cancel_sale(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let mut conn = state.conn()?;
    cancel(&mut conn, state.session_user(), id)
}

/// Enregistre la facture PDF à l'emplacement choisi par l'utilisateur.
#[tauri::command]
pub fn export_invoice_pdf(state: State<'_, AppState>, id: i64, path: String) -> AppResult<()> {
    let conn = state.conn()?;
    let bytes = invoice_pdf(&conn, state.session_user(), id)?;
    std::fs::write(Path::new(&path), bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::settings::Settings;
    use crate::services::pdf::contains;
    use crate::services::vat::PriceMode;
    use crate::test_support::*;

    struct Fixture {
        t: TestDb,
        /// Bougie : 10,000 HT, TVA 19 %, achat 6,000, stock 10.
        plugs: i64,
        /// Huile : 20,000 HT, TVA 7 %, achat 12,000, stock 5.
        oil: i64,
    }

    /// Prix saisis HT pour des montants faciles à vérifier.
    fn fixture() -> Fixture {
        let mut t = TestDb::new();
        settings::update(&mut t.conn, Some(t.owner), &Settings { price_mode: PriceMode::Ht, ..Settings::default() })
            .unwrap();
        let normal = t.add_rate("Normal", 19.0);
        let reduced = t.add_rate("Réduit", 7.0);
        let plugs = t.add_part("BG", "Bougie", normal, 10, 10_000, 6_000);
        let oil = t.add_part("HU", "Huile", reduced, 5, 20_000, 12_000);
        Fixture { t, plugs, oil }
    }

    fn sale(items: &[(i64, i64)], discount: f64) -> SaleInput {
        SaleInput {
            items: items.iter().map(|&(part_id, quantity)| SaleItemInput { part_id, quantity }).collect(),
            discount_percent: discount,
            payment_method: "cash".into(),
            buyer_label: None,
        }
    }

    fn stock(t: &TestDb, part: i64) -> i64 {
        t.conn.query_row("SELECT quantity FROM parts WHERE id = ?1", [part], |r| r.get(0)).unwrap()
    }

    /// Critère d'acceptation : une vente met à jour le stock immédiatement.
    #[test]
    fn sale_decreases_stock_and_records_everything() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let id = create(
            &mut f.t.conn,
            owner,
            &SaleInput { buyer_label: Some("  Garage Ben Ali ".into()), ..sale(&[(f.plugs, 2), (f.oil, 1)], 0.0) },
        )
        .unwrap();

        assert_eq!(stock(&f.t, f.plugs), 8);
        assert_eq!(stock(&f.t, f.oil), 4);

        let detail = get(&f.t.conn, owner, id).unwrap();
        assert_eq!(detail.invoice_number, "FAC-000001");
        assert_eq!(detail.buyer_label.as_deref(), Some("Garage Ben Ali"));
        assert_eq!(detail.status, "valid");
        assert_eq!(detail.payment_label, "Espèces");
        // 2 × 10,000 à 19 % + 1 × 20,000 à 7 %
        assert_eq!((detail.total_ht, detail.total_vat, detail.total_ttc), (40_000, 5_200, 45_200));
        // Critère 14.3 : deux taux → deux lignes de TVA exactes.
        assert_eq!(
            detail.vat_by_rate,
            vec![
                VatSummary { rate_percent: 7.0, base_ht: 20_000, vat: 1_400 },
                VatSummary { rate_percent: 19.0, base_ht: 20_000, vat: 3_800 },
            ]
        );
        assert_eq!(detail.items[0].unit_price_ht, 10_000);
        assert_eq!(detail.items[0].total_ttc, 23_800);

        // Le taux et le prix d'achat sont copiés dans la ligne.
        let (rate, purchase): (f64, i64) = f
            .t
            .conn
            .query_row("SELECT vat_rate_percent, unit_purchase_price FROM sale_items WHERE part_id = ?1", [f.plugs], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((rate, purchase), (19.0, 6_000));

        let movements: Vec<(i64, String, i64, i64)> = f
            .t
            .conn
            .prepare("SELECT part_id, type, quantity, ref_id FROM stock_movements ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(movements, vec![(f.plugs, "sale".to_string(), -2, id), (f.oil, "sale".to_string(), -1, id)]);
    }

    #[test]
    fn invoice_numbers_follow_each_other_without_gaps() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let first = create(&mut f.t.conn, owner, &sale(&[(f.plugs, 1)], 0.0)).unwrap();
        // Une vente refusée ne consomme pas de numéro.
        assert!(create(&mut f.t.conn, owner, &sale(&[(f.plugs, 999)], 0.0)).is_err());
        let second = create(&mut f.t.conn, owner, &sale(&[(f.plugs, 1)], 0.0)).unwrap();
        assert_eq!(get(&f.t.conn, owner, first).unwrap().invoice_number, "FAC-000001");
        assert_eq!(get(&f.t.conn, owner, second).unwrap().invoice_number, "FAC-000002");
    }

    #[test]
    fn stock_is_checked_and_a_refused_sale_saves_nothing() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        // La seconde ligne dépasse le stock : la première ne doit pas être enregistrée.
        let refused = create(&mut f.t.conn, owner, &sale(&[(f.plugs, 2), (f.oil, 6)], 0.0)).unwrap_err();
        assert!(refused.to_string().contains("Stock insuffisant"));
        // Deux lignes de la même pièce sont additionnées avant le contrôle.
        assert!(create(&mut f.t.conn, owner, &sale(&[(f.plugs, 6), (f.plugs, 5)], 0.0)).is_err());
        assert!(create(&mut f.t.conn, owner, &sale(&[], 0.0)).is_err());
        assert!(create(&mut f.t.conn, owner, &sale(&[(f.plugs, 0)], 0.0)).is_err());
        assert!(create(&mut f.t.conn, owner, &sale(&[(999, 1)], 0.0)).is_err());
        assert!(create(&mut f.t.conn, owner, &SaleInput { payment_method: "troc".into(), ..sale(&[(f.plugs, 1)], 0.0) }).is_err());
        f.t.conn.execute("UPDATE parts SET active = 0 WHERE id = ?1", [f.oil]).unwrap();
        assert!(create(&mut f.t.conn, owner, &sale(&[(f.oil, 1)], 0.0)).is_err());

        assert_eq!(stock(&f.t, f.plugs), 10);
        assert_eq!(f.t.count("SELECT COUNT(*) FROM sales"), 0);
        assert_eq!(f.t.count("SELECT COUNT(*) FROM sale_items"), 0);
        assert_eq!(f.t.count("SELECT COUNT(*) FROM stock_movements"), 0);

        // Exactement tout le stock : accepté, le stock tombe à zéro, jamais en dessous.
        create(&mut f.t.conn, owner, &sale(&[(f.plugs, 6), (f.plugs, 4)], 0.0)).unwrap();
        assert_eq!(stock(&f.t, f.plugs), 0);
        assert_eq!(f.t.count("SELECT COUNT(*) FROM sale_items"), 1);
    }

    #[test]
    fn discount_is_limited_by_the_profile() {
        let mut f = fixture();
        let vendeur = Some(f.t.add_user("vendeur1", "Vendeur"));
        let magasinier = Some(f.t.add_user("magasinier1", "Magasinier"));

        // Vendeur : remise jusqu'à 5 %.
        let id = create(&mut f.t.conn, vendeur, &sale(&[(f.plugs, 1)], 5.0)).unwrap();
        let detail = get(&f.t.conn, vendeur, id).unwrap();
        // 10,000 − 5 % = 9,500 HT ; TVA 19 % = 1,805
        assert_eq!((detail.total_ht, detail.total_vat, detail.total_ttc), (9_500, 1_805, 11_305));
        assert_eq!(detail.discount_percent, 5.0);

        let refused = create(&mut f.t.conn, vendeur, &sale(&[(f.plugs, 1)], 5.01)).unwrap_err();
        assert!(matches!(refused, AppError::Forbidden(_)));
        assert!(refused.to_string().contains("5 %"));
        assert!(create(&mut f.t.conn, vendeur, &sale(&[(f.plugs, 1)], -1.0)).is_err());

        // Le Magasinier n'a pas sales.create.
        assert!(matches!(create(&mut f.t.conn, magasinier, &sale(&[(f.plugs, 1)], 0.0)), Err(AppError::Forbidden(_))));
        assert!(preview(&f.t.conn, magasinier, &sale(&[(f.plugs, 1)], 0.0)).is_err());
        assert!(create(&mut f.t.conn, None, &sale(&[(f.plugs, 1)], 0.0)).is_err());

        // Sans sales.discount, aucune remise même minime.
        f.t.conn.execute("DELETE FROM profile_permissions WHERE permission = 'sales.discount'", []).unwrap();
        assert!(matches!(create(&mut f.t.conn, vendeur, &sale(&[(f.plugs, 1)], 1.0)), Err(AppError::Forbidden(_))));
        assert!(create(&mut f.t.conn, vendeur, &sale(&[(f.plugs, 1)], 0.0)).is_ok());

        // Le Propriétaire peut aller jusqu'à 100 %.
        assert!(create(&mut f.t.conn, Some(f.t.owner), &sale(&[(f.plugs, 1)], 50.0)).is_ok());
        assert_eq!(stock(&f.t, f.plugs), 7);
    }

    #[test]
    fn preview_gives_the_same_amounts_as_the_saved_sale() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let input = sale(&[(f.plugs, 3), (f.oil, 2)], 2.5);
        let shown = preview(&f.t.conn, owner, &input).unwrap();
        assert_eq!(stock(&f.t, f.plugs), 10, "l'aperçu n'enregistre rien");

        let id = create(&mut f.t.conn, owner, &input).unwrap();
        let saved = get(&f.t.conn, owner, id).unwrap();
        assert_eq!((shown.total_ht, shown.total_vat, shown.total_ttc), (saved.total_ht, saved.total_vat, saved.total_ttc));
        assert_eq!(shown.vat_by_rate, saved.vat_by_rate);
        assert_eq!(shown.lines[0].total_ttc, saved.items[0].total_ttc);
    }

    #[test]
    fn prices_entered_including_tax_are_split_correctly() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        settings::update(&mut f.t.conn, owner, &Settings { price_mode: PriceMode::Ttc, ..Settings::default() }).unwrap();
        // 11,900 TTC à 19 % → 10,000 HT + 1,900 de TVA.
        f.t.conn.execute("UPDATE parts SET sell_price = 11900 WHERE id = ?1", [f.plugs]).unwrap();
        let id = create(&mut f.t.conn, owner, &sale(&[(f.plugs, 2)], 0.0)).unwrap();
        let detail = get(&f.t.conn, owner, id).unwrap();
        assert_eq!((detail.total_ht, detail.total_vat, detail.total_ttc), (20_000, 3_800, 23_800));
        assert_eq!(detail.items[0].unit_price_ht, 10_000);
        assert_eq!(detail.items[0].unit_price_ttc, 11_900);

        // Même avec une remise, la facture montre le prix de vente de la pièce.
        let id = create(&mut f.t.conn, owner, &sale(&[(f.plugs, 3)], 5.0)).unwrap();
        assert_eq!(get(&f.t.conn, owner, id).unwrap().items[0].unit_price_ttc, 11_900);
    }

    #[test]
    fn store_not_subject_to_vat_sells_without_vat() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        settings::update(&mut f.t.conn, owner, &Settings { vat_enabled: false, price_mode: PriceMode::Ht, ..Settings::default() })
            .unwrap();
        let id = create(&mut f.t.conn, owner, &sale(&[(f.plugs, 2)], 0.0)).unwrap();
        let detail = get(&f.t.conn, owner, id).unwrap();
        assert_eq!((detail.total_ht, detail.total_vat, detail.total_ttc), (20_000, 0, 20_000));
        assert!(detail.vat_by_rate.is_empty(), "aucune ligne TVA sur la facture");
        let bytes = invoice_pdf(&f.t.conn, owner, id).unwrap();
        assert!(!contains(&bytes, "TVA"));
        assert!(contains(&bytes, "NoomenCycle"));
    }

    /// Critère 14.3 : changer un taux après coup n'altère pas la facture émise.
    #[test]
    fn later_changes_never_alter_an_issued_invoice() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let id = create(&mut f.t.conn, owner, &sale(&[(f.plugs, 2), (f.oil, 1)], 0.0)).unwrap();
        let before = get(&f.t.conn, owner, id).unwrap();

        f.t.conn
            .execute_batch(
                "UPDATE vat_rates SET rate_percent = 7 WHERE rate_percent = 19;
                 UPDATE parts SET sell_price = 99999, purchase_price = 1;",
            )
            .unwrap();

        let after = get(&f.t.conn, owner, id).unwrap();
        assert_eq!((after.total_ht, after.total_vat, after.total_ttc), (before.total_ht, before.total_vat, before.total_ttc));
        assert_eq!(after.vat_by_rate, before.vat_by_rate);
        assert_eq!(after.items[0].vat_rate_percent, 19.0);
        assert_eq!(f.t.count("SELECT unit_purchase_price FROM sale_items WHERE part_id = 1"), 6_000);
    }

    #[test]
    fn return_puts_the_part_back_in_stock_with_a_trace() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let id = create(&mut f.t.conn, owner, &sale(&[(f.plugs, 4)], 0.0)).unwrap();
        assert_eq!(stock(&f.t, f.plugs), 6);

        let return_id = return_part(&mut f.t.conn, owner, id, f.plugs, 1, Some(" Mauvais modèle ")).unwrap();
        assert_eq!(stock(&f.t, f.plugs), 7);
        return_part(&mut f.t.conn, owner, id, f.plugs, 3, None).unwrap();
        assert_eq!(stock(&f.t, f.plugs), 10);

        // On ne peut pas retourner plus que ce qui a été vendu, ni une pièce absente de la vente.
        assert!(return_part(&mut f.t.conn, owner, id, f.plugs, 1, None).is_err());
        assert!(return_part(&mut f.t.conn, owner, id, f.oil, 1, None).is_err());
        assert!(return_part(&mut f.t.conn, owner, id, f.plugs, 0, None).is_err());
        assert!(return_part(&mut f.t.conn, owner, 999, f.plugs, 1, None).is_err());
        assert_eq!(stock(&f.t, f.plugs), 10);

        let detail = get(&f.t.conn, owner, id).unwrap();
        assert_eq!(detail.items[0].returned_quantity, 4);
        assert_eq!(detail.returns.len(), 2);
        assert_eq!(detail.returns[0].reason.as_deref(), Some("Mauvais modèle"));

        let (kind, quantity, reference): (String, i64, i64) = f
            .t
            .conn
            .query_row("SELECT type, quantity, ref_id FROM stock_movements WHERE type = 'return' ORDER BY id LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!((kind.as_str(), quantity, reference), ("return", 1, return_id));
        assert_eq!(f.t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'sale.return'"), 2);
    }

    #[test]
    fn cancelling_a_sale_restores_the_remaining_stock() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        let id = create(&mut f.t.conn, owner, &sale(&[(f.plugs, 4), (f.oil, 2)], 0.0)).unwrap();
        return_part(&mut f.t.conn, owner, id, f.plugs, 1, None).unwrap();
        assert_eq!((stock(&f.t, f.plugs), stock(&f.t, f.oil)), (7, 3));

        cancel(&mut f.t.conn, owner, id).unwrap();
        // Seules les 3 bougies non retournées reviennent : le stock retrouve sa valeur de départ.
        assert_eq!((stock(&f.t, f.plugs), stock(&f.t, f.oil)), (10, 5));
        assert_eq!(f.t.count("SELECT SUM(quantity) FROM stock_movements"), 0);

        let detail = get(&f.t.conn, owner, id).unwrap();
        assert_eq!(detail.status, "cancelled");
        assert_eq!(detail.invoice_number, "FAC-000001", "le numéro est conservé");
        assert_eq!(f.t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'sale.cancelled'"), 1);

        assert!(cancel(&mut f.t.conn, owner, id).is_err(), "pas de double annulation");
        assert!(return_part(&mut f.t.conn, owner, id, f.oil, 1, None).is_err(), "pas de retour sur une vente annulée");
        assert_eq!((stock(&f.t, f.plugs), stock(&f.t, f.oil)), (10, 5));
        assert!(contains(&invoice_pdf(&f.t.conn, owner, id).unwrap(), "FACTURE ANNULÉE"));
    }

    #[test]
    fn returns_and_cancellations_need_their_permissions() {
        let mut f = fixture();
        let vendeur = Some(f.t.add_user("vendeur1", "Vendeur"));
        let id = create(&mut f.t.conn, vendeur, &sale(&[(f.plugs, 2)], 0.0)).unwrap();

        // Le Vendeur par défaut n'a ni sales.return ni sales.cancel.
        assert!(matches!(return_part(&mut f.t.conn, vendeur, id, f.plugs, 1, None), Err(AppError::Forbidden(_))));
        assert!(matches!(cancel(&mut f.t.conn, vendeur, id), Err(AppError::Forbidden(_))));
        assert_eq!(stock(&f.t, f.plugs), 8);
        assert_eq!(get(&f.t.conn, vendeur, id).unwrap().status, "valid");

        // Le Magasinier n'a aucune permission de vente : pas d'accès à l'historique.
        let magasinier = Some(f.t.add_user("magasinier1", "Magasinier"));
        assert!(get(&f.t.conn, magasinier, id).is_err());
        assert!(list(&f.t.conn, magasinier, None, None, None, None).is_err());
        assert!(invoice_pdf(&f.t.conn, magasinier, id).is_err());
    }

    #[test]
    fn history_is_searchable() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        create(&mut f.t.conn, owner, &SaleInput { buyer_label: Some("Garage Ben Ali".into()), ..sale(&[(f.plugs, 1)], 0.0) }).unwrap();
        create(&mut f.t.conn, owner, &sale(&[(f.plugs, 1)], 0.0)).unwrap();
        f.t.conn.execute("UPDATE sales SET date = '2026-01-15T10:00:00Z' WHERE id = 1", []).unwrap();

        let all = list(&f.t.conn, owner, None, None, None, None).unwrap();
        assert_eq!(all.total, 2);
        assert_eq!(all.items[0].invoice_number, "FAC-000002", "la plus récente d'abord");
        assert_eq!(list(&f.t.conn, owner, Some("ben ali"), None, None, None).unwrap().total, 1);
        assert_eq!(list(&f.t.conn, owner, Some("000002"), None, None, None).unwrap().total, 1);
        assert_eq!(list(&f.t.conn, owner, None, Some("2026-01-01"), Some("2026-01-31"), None).unwrap().total, 1);
        assert_eq!(list(&f.t.conn, owner, None, Some("2026-02-01"), None, None).unwrap().total, 1);
    }

    /// Validation de l'étape 6 : facture avec total HT, TVA par taux et TTC exacts.
    #[test]
    fn invoice_pdf_carries_the_exact_amounts() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        store::update(
            &mut f.t.conn,
            owner,
            &store::StoreInfo { name: "Moto Pièces Karoui".into(), ..store::StoreInfo::default() },
        )
        .unwrap();
        let id = create(
            &mut f.t.conn,
            owner,
            &SaleInput { buyer_label: Some("Garage Ben Ali".into()), ..sale(&[(f.plugs, 2), (f.oil, 1)], 0.0) },
        )
        .unwrap();
        let bytes = invoice_pdf(&f.t.conn, owner, id).unwrap();
        for expected in [
            "Moto Pièces Karoui",
            "N° FAC-000001",
            "Garage Ben Ali",
            "(11,900)",
            "(23,800)",
            "(21,400)",
            "(45,200 DT)",
            "Vendeur : patron",
        ] {
            assert!(contains(&bytes, expected), "texte absent de la facture : {expected}");
        }
        assert!(!contains(&bytes, "TVA") && !contains(&bytes, "HT"));
    }

    // --- Test de coupure (section 16.5) --------------------------------------

    /// Processus fils : commence une vente puis meurt brutalement avant la validation.
    /// Ne fait rien quand il est lancé normalement avec les autres tests.
    #[test]
    fn crash_child_helper() {
        let Ok(dir) = std::env::var("MOTOSTOCK_CRASH_DIR") else { return };
        let conn = crate::db::open_in(Path::new(&dir)).unwrap();
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             INSERT INTO sales (invoice_number, date, total_ht, total_vat, total_ttc, payment_method, user_id)
             VALUES ('FAC-CRASH', '2026-11-26T10:00:00Z', 10000, 1900, 11900, 'cash', 1);
             INSERT INTO sale_items (sale_id, part_id, quantity, unit_price_ht, vat_rate_percent, vat_amount, unit_purchase_price, total_ht)
             VALUES (last_insert_rowid(), 1, 3, 10000, 19, 1900, 6000, 30000);
             UPDATE parts SET quantity = quantity - 3 WHERE id = 1;
             INSERT INTO stock_movements (part_id, type, quantity, date, reason, user_id)
             VALUES (1, 'sale', -3, '2026-11-26T10:00:00Z', 'Vente FAC-CRASH', 1);",
        )
        .unwrap();
        // Coupure de courant simulée : le processus s'arrête net, sans COMMIT ni fermeture propre.
        std::process::abort();
    }

    #[test]
    fn killing_the_process_mid_sale_leaves_no_partial_sale() {
        let mut f = fixture();
        let owner = Some(f.t.owner);
        // Une première vente, validée, doit survivre à la coupure.
        create(&mut f.t.conn, owner, &sale(&[(f.plugs, 1)], 0.0)).unwrap();
        let dir = f.t.dir().to_path_buf();

        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "commands::sales::tests::crash_child_helper", "--nocapture", "--test-threads=1"])
            .env("MOTOSTOCK_CRASH_DIR", &dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(!status.success(), "le processus fils devait mourir brutalement");

        // Redémarrage : la base est saine et la vente interrompue n'existe pas du tout.
        drop(f.t.conn);
        let conn = crate::db::open_in(&dir).unwrap();
        let check: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
        assert_eq!(check, "ok");
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(count("SELECT COUNT(*) FROM sales"), 1);
        assert_eq!(count("SELECT COUNT(*) FROM sales WHERE invoice_number = 'FAC-CRASH'"), 0);
        assert_eq!(count("SELECT COUNT(*) FROM sale_items"), 1);
        assert_eq!(count("SELECT COUNT(*) FROM stock_movements"), 1);
        assert_eq!(count("SELECT quantity FROM parts WHERE id = 1"), 9, "seule la vente validée a diminué le stock");
    }
}
