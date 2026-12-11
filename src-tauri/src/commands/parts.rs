//! Catalogue des pièces (section 4.1) : fiche, recherche, filtres.
//!
//! Permissions :
//!  * `parts.view` : consulter ;
//!  * `parts.edit` : ajouter et modifier ;
//!  * `parts.delete` : désactiver ou réactiver ;
//!  * `prices.sell.edit` : fixer ou changer un prix de vente ;
//!  * `prices.purchase.view` : voir, fixer ou changer un prix d'achat.
//!
//! La quantité en stock ne se modifie jamais par la fiche : elle ne bouge que
//! par un mouvement de stock (stock initial, achat, vente, retour, ajustement).

use rusqlite::types::ToSql;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::{activity, catalog, suppliers};
use crate::auth::session::{self, CurrentUser};
use crate::auth::permissions;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const MAX_PAGE_SIZE: i64 = 200;
const DEFAULT_PAGE_SIZE: i64 = 50;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartInput {
    pub reference: String,
    pub name: String,
    /// Nom de la marque ; créée si elle n'existe pas encore.
    pub brand: Option<String>,
    /// Nom de la catégorie ; créée si elle n'existe pas encore.
    pub category: Option<String>,
    /// Nom de la marque de moto ; créée si elle n'existe pas encore.
    #[serde(default)]
    pub moto_brand: Option<String>,
    /// Nom du fournisseur ; créé s'il n'existe pas encore. Vide : aucun.
    /// `None` : ne pas y toucher.
    #[serde(default)]
    pub supplier: Option<String>,
    pub compatible_models: Option<String>,
    /// `None` : ne pas toucher au prix (0 à la création).
    pub purchase_price: Option<i64>,
    pub sell_price: Option<i64>,
    /// `None` : taux de TVA par défaut.
    pub vat_rate_id: Option<i64>,
    /// Stock initial, pris en compte à la création seulement.
    pub quantity: Option<i64>,
    #[serde(default)]
    pub min_stock: i64,
    pub location: Option<String>,
    pub barcode: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub id: i64,
    pub reference: String,
    pub name: String,
    pub brand_id: Option<i64>,
    pub brand_name: Option<String>,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub moto_brand_id: Option<i64>,
    pub moto_brand_name: Option<String>,
    /// Absents si le profil ne gère ni les fournisseurs ni les achats.
    pub supplier_id: Option<i64>,
    pub supplier_name: Option<String>,
    pub compatible_models: Option<String>,
    /// Absent si le profil n'a pas `prices.purchase.view`.
    pub purchase_price: Option<i64>,
    pub sell_price: i64,
    pub vat_rate_id: i64,
    pub vat_rate_name: String,
    pub vat_rate_percent: f64,
    pub quantity: i64,
    pub min_stock: i64,
    pub location: Option<String>,
    pub barcode: Option<String>,
    pub active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartQuery {
    pub search: Option<String>,
    pub category_id: Option<i64>,
    pub brand_id: Option<i64>,
    /// `normal`, `low` (faible) ou `out` (rupture).
    pub stock_state: Option<String>,
    #[serde(default)]
    pub include_inactive: bool,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartPage {
    pub items: Vec<Part>,
    pub total: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VatOption {
    pub id: i64,
    pub name: String,
    pub rate_percent: f64,
    pub is_default: bool,
}

const SELECT_PART: &str = "SELECT p.id, p.reference, p.name, p.brand_id, b.name, p.category_id, c.name,
        p.compatible_models, p.purchase_price, p.sell_price, p.vat_rate_id, v.name, v.rate_percent,
        p.quantity, p.min_stock, p.location, p.barcode, p.active, p.created_at, p.moto_brand_id, m.name,
        p.supplier_id, s.name
 FROM parts p
 LEFT JOIN brands b ON b.id = p.brand_id
 LEFT JOIN categories c ON c.id = p.category_id
 LEFT JOIN moto_brands m ON m.id = p.moto_brand_id
 LEFT JOIN suppliers s ON s.id = p.supplier_id
 JOIN vat_rates v ON v.id = p.vat_rate_id";

fn map_part(row: &Row, show_purchase_price: bool) -> rusqlite::Result<Part> {
    Ok(Part {
        id: row.get(0)?,
        reference: row.get(1)?,
        name: row.get(2)?,
        brand_id: row.get(3)?,
        brand_name: row.get(4)?,
        category_id: row.get(5)?,
        category_name: row.get(6)?,
        moto_brand_id: row.get(19)?,
        moto_brand_name: row.get(20)?,
        supplier_id: row.get(21)?,
        supplier_name: row.get(22)?,
        compatible_models: row.get(7)?,
        purchase_price: if show_purchase_price { Some(row.get(8)?) } else { None },
        sell_price: row.get(9)?,
        vat_rate_id: row.get(10)?,
        vat_rate_name: row.get(11)?,
        vat_rate_percent: row.get(12)?,
        quantity: row.get(13)?,
        min_stock: row.get(14)?,
        location: row.get(15)?,
        barcode: row.get(16)?,
        active: row.get::<_, i64>(17)? != 0,
        created_at: row.get(18)?,
    })
}

/// Condition SQL d'un état de stock : rupture (0 ou moins), faible (au seuil
/// minimum ou en dessous), normal (au-dessus du seuil).
pub fn stock_state_condition(state: &str) -> AppResult<&'static str> {
    match state {
        "out" => Ok("p.quantity <= 0"),
        "low" => Ok("p.quantity > 0 AND p.quantity <= p.min_stock"),
        "normal" => Ok("p.quantity > 0 AND p.quantity > p.min_stock"),
        other => Err(AppError::Validation(format!("État de stock inconnu : « {other} »."))),
    }
}

fn escape_like(term: &str) -> String {
    let mut pattern = String::with_capacity(term.len() + 2);
    pattern.push('%');
    for c in term.chars() {
        if matches!(c, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

fn clean(text: &Option<String>) -> Option<String> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

/// Recherche paginée. Chaque mot saisi doit se retrouver dans la référence, la
/// désignation, la catégorie, la marque, la marque de moto, les modèles
/// compatibles ou le code-barres.
pub fn search(conn: &Connection, session: Option<i64>, query: &PartQuery) -> AppResult<PartPage> {
    let actor = session::authorize(conn, session, permissions::PARTS_VIEW)?;
    let show_supplier = suppliers::can_see(&actor);

    let mut conditions: Vec<String> = Vec::new();
    let mut params: Vec<Box<dyn ToSql>> = Vec::new();

    if !query.include_inactive {
        conditions.push("p.active = 1".into());
    }
    if let Some(category) = query.category_id {
        params.push(Box::new(category));
        conditions.push(format!("p.category_id = ?{}", params.len()));
    }
    if let Some(brand) = query.brand_id {
        params.push(Box::new(brand));
        conditions.push(format!("p.brand_id = ?{}", params.len()));
    }
    if let Some(state) = query.stock_state.as_deref().filter(|s| !s.is_empty()) {
        conditions.push(format!("({})", stock_state_condition(state)?));
    }
    for term in query.search.as_deref().unwrap_or("").split_whitespace().take(8) {
        params.push(Box::new(escape_like(term)));
        let n = params.len();
        let by_supplier =
            if show_supplier { format!(" OR s.name LIKE ?{n} ESCAPE '\\'") } else { String::new() };
        conditions.push(format!(
            "(p.reference LIKE ?{n} ESCAPE '\\' OR p.name LIKE ?{n} ESCAPE '\\' \
             OR c.name LIKE ?{n} ESCAPE '\\' OR b.name LIKE ?{n} ESCAPE '\\' \
             OR m.name LIKE ?{n} ESCAPE '\\' OR p.compatible_models LIKE ?{n} ESCAPE '\\' \
             OR p.barcode LIKE ?{n} ESCAPE '\\'{by_supplier})"
        ));
    }
    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conditions.join(" AND "))
    };

    let filter_params: Vec<&dyn ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let total: i64 = conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM parts p
             LEFT JOIN brands b ON b.id = p.brand_id
             LEFT JOIN categories c ON c.id = p.category_id
             LEFT JOIN moto_brands m ON m.id = p.moto_brand_id
             LEFT JOIN suppliers s ON s.id = p.supplier_id{where_clause}"
        ),
        filter_params.as_slice(),
        |r| r.get(0),
    )?;

    let page_size = query.page_size.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
    let offset = (query.page.unwrap_or(1).max(1) - 1) * page_size;
    let mut all_params = filter_params;
    all_params.push(&page_size);
    all_params.push(&offset);
    let (limit_n, offset_n) = (all_params.len() - 1, all_params.len());

    let show_purchase = actor.has(permissions::PRICES_PURCHASE_VIEW);
    let mut stmt = conn.prepare(&format!(
        "{SELECT_PART}{where_clause} ORDER BY p.name, p.id LIMIT ?{limit_n} OFFSET ?{offset_n}"
    ))?;
    let mut items = stmt
        .query_map(all_params.as_slice(), |r| map_part(r, show_purchase))?
        .collect::<Result<Vec<_>, _>>()?;
    if !show_supplier {
        items.iter_mut().for_each(hide_supplier);
    }
    Ok(PartPage { items, total })
}

fn hide_supplier(part: &mut Part) {
    part.supplier_id = None;
    part.supplier_name = None;
}

/// Enregistre le fournisseur saisi dans une fiche (voir [`PartInput::supplier`]).
fn save_supplier(
    tx: &Transaction,
    actor: &CurrentUser,
    part_id: i64,
    wanted: &Option<String>,
    current: Option<&str>,
) -> AppResult<()> {
    let Some(wanted) = wanted.as_deref().map(str::trim) else { return Ok(()) };
    if wanted == current.unwrap_or("") {
        return Ok(());
    }
    let supplier_id = if wanted.is_empty() {
        if !suppliers::can_see(actor) {
            actor.require(permissions::SUPPLIERS_MANAGE)?;
        }
        None
    } else {
        Some(suppliers::find_or_create(tx, actor, wanted)?)
    };
    tx.execute("UPDATE parts SET supplier_id = ?2 WHERE id = ?1", rusqlite::params![part_id, supplier_id])?;
    Ok(())
}

fn fetch(conn: &Connection, id: i64, show_purchase: bool) -> AppResult<Part> {
    conn.query_row(&format!("{SELECT_PART} WHERE p.id = ?1"), [id], |r| map_part(r, show_purchase))
        .optional()?
        .ok_or_else(|| AppError::Validation("Pièce introuvable.".into()))
}

pub fn get(conn: &Connection, session: Option<i64>, id: i64) -> AppResult<Part> {
    let actor = session::authorize(conn, session, permissions::PARTS_VIEW)?;
    let mut part = fetch(conn, id, actor.has(permissions::PRICES_PURCHASE_VIEW))?;
    if !suppliers::can_see(&actor) {
        hide_supplier(&mut part);
    }
    Ok(part)
}

/// Taux de TVA actifs, pour la fiche d'une pièce.
pub fn vat_options(conn: &Connection, session: Option<i64>) -> AppResult<Vec<VatOption>> {
    session::authorize(conn, session, permissions::PARTS_VIEW)?;
    let mut stmt = conn.prepare(
        "SELECT id, name, rate_percent, is_default FROM vat_rates WHERE active = 1
         ORDER BY is_default DESC, rate_percent DESC",
    )?;
    let options = stmt
        .query_map([], |r| {
            Ok(VatOption {
                id: r.get(0)?,
                name: r.get(1)?,
                rate_percent: r.get(2)?,
                is_default: r.get::<_, i64>(3)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(options)
}

/// Première lettre d'un nom, en majuscule et sans accent ; `X` si le nom est vide.
fn initial(name: Option<&str>) -> char {
    let first = name.and_then(|n| n.trim().chars().find(|c| c.is_alphanumeric()));
    let upper = match first {
        Some(c) => c.to_uppercase().next().unwrap_or('X'),
        None => return 'X',
    };
    match upper {
        'À' | 'Â' | 'Ä' | 'Á' | 'Ã' => 'A',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'Î' | 'Ï' | 'Í' => 'I',
        'Ô' | 'Ö' | 'Ó' => 'O',
        'Ù' | 'Û' | 'Ü' | 'Ú' => 'U',
        'Ç' => 'C',
        'Ÿ' => 'Y',
        c if c.is_ascii_alphanumeric() => c,
        _ => 'X',
    }
}

/// Prochaine référence libre pour une pièce : première lettre de la catégorie,
/// de la marque et de la marque de moto, puis un numéro sur quatre chiffres
/// (« FBY-0001 » pour Freinage, Brembo, Yamaha).
pub fn next_reference(
    conn: &Connection,
    category: Option<&str>,
    brand: Option<&str>,
    moto_brand: Option<&str>,
) -> AppResult<String> {
    let prefix: String = [initial(category), initial(brand), initial(moto_brand)].iter().collect();
    let mut stmt = conn.prepare("SELECT reference FROM parts WHERE reference LIKE ?1")?;
    let highest = stmt
        .query_map([format!("{prefix}-%")], |r| r.get::<_, String>(0))?
        .filter_map(|r| r.ok())
        .filter_map(|reference| reference[prefix.len() + 1..].parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    Ok(format!("{prefix}-{:04}", highest + 1))
}

/// Champs texte validés d'une fiche.
struct Cleaned {
    reference: String,
    name: String,
}

fn validate_texts(input: &PartInput) -> AppResult<Cleaned> {
    let reference = input.reference.trim();
    if reference.is_empty() || reference.chars().count() > 60 {
        return Err(AppError::Validation(
            "La référence est obligatoire (60 caractères au plus).".into(),
        ));
    }
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(AppError::Validation(
            "La désignation est obligatoire (200 caractères au plus).".into(),
        ));
    }
    if input.min_stock < 0 {
        return Err(AppError::Validation("Le seuil minimum ne peut pas être négatif.".into()));
    }
    for (label, price) in [("d'achat", input.purchase_price), ("de vente", input.sell_price)] {
        if price.is_some_and(|p| p < 0) {
            return Err(AppError::Validation(format!("Le prix {label} ne peut pas être négatif.")));
        }
    }
    Ok(Cleaned { reference: reference.to_string(), name: name.to_string() })
}

fn ensure_reference_free(conn: &Connection, reference: &str, except_id: Option<i64>) -> AppResult<()> {
    let taken: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM parts WHERE reference = ?1 AND id IS NOT ?2)",
        rusqlite::params![reference, except_id],
        |r| r.get(0),
    )?;
    if taken {
        return Err(AppError::Validation(format!("La référence « {reference} » existe déjà.")));
    }
    Ok(())
}

/// Vérifie le taux de TVA choisi, ou renvoie le taux par défaut.
pub fn resolve_vat_rate(conn: &Connection, vat_rate_id: Option<i64>) -> AppResult<i64> {
    match vat_rate_id {
        Some(id) => {
            let active: Option<i64> = conn
                .query_row("SELECT active FROM vat_rates WHERE id = ?1", [id], |r| r.get(0))
                .optional()?;
            match active {
                Some(1) => Ok(id),
                Some(_) => Err(AppError::Validation("Ce taux de TVA est désactivé.".into())),
                None => Err(AppError::Validation("Taux de TVA introuvable.".into())),
            }
        }
        None => conn
            .query_row(
                "SELECT id FROM vat_rates WHERE is_default = 1 AND active = 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| {
                AppError::Validation(
                    "Aucun taux de TVA par défaut. Fixez d'abord le taux dans Paramètres > TVA et devise."
                        .into(),
                )
            }),
    }
}

fn require_price_permission(actor: &CurrentUser, permission: &str, changes: bool) -> AppResult<()> {
    if changes {
        actor.require(permission)?;
    }
    Ok(())
}

/// Insère une pièce et, s'il y a un stock initial, le mouvement correspondant.
/// Usage interne (fiche et import) : permissions et validation faites par l'appelant.
pub(super) fn insert_part(
    tx: &Transaction,
    actor_id: i64,
    input: &PartInput,
    vat_rate_id: i64,
    initial_stock_reason: &str,
) -> AppResult<i64> {
    let brand_id = match clean(&input.brand) {
        Some(name) => Some(catalog::find_or_create(tx, catalog::Kind::Brand, &name)?),
        None => None,
    };
    let category_id = match clean(&input.category) {
        Some(name) => Some(catalog::find_or_create(tx, catalog::Kind::Category, &name)?),
        None => None,
    };
    let moto_brand_id = match clean(&input.moto_brand) {
        Some(name) => Some(catalog::find_or_create(tx, catalog::Kind::MotoBrand, &name)?),
        None => None,
    };
    let quantity = input.quantity.unwrap_or(0);
    tx.execute(
        "INSERT INTO parts (reference, name, brand_id, category_id, compatible_models, purchase_price,
                            sell_price, vat_rate_id, quantity, min_stock, location, barcode, moto_brand_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        rusqlite::params![
            input.reference.trim(),
            input.name.trim(),
            brand_id,
            category_id,
            clean(&input.compatible_models),
            input.purchase_price.unwrap_or(0),
            input.sell_price.unwrap_or(0),
            vat_rate_id,
            quantity,
            input.min_stock,
            clean(&input.location),
            clean(&input.barcode),
            moto_brand_id,
        ],
    )?;
    let id = tx.last_insert_rowid();
    if quantity != 0 {
        tx.execute(
            "INSERT INTO stock_movements (part_id, type, quantity, date, reason, user_id)
             VALUES (?1, 'adjustment', ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4)",
            rusqlite::params![id, quantity, initial_stock_reason, actor_id],
        )?;
    }
    Ok(id)
}

/// Crée une pièce. Si la référence est laissée vide, elle est générée
/// automatiquement (voir [`next_reference`]).
pub fn create(conn: &mut Connection, session: Option<i64>, input: &PartInput) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::PARTS_EDIT)?;
    let generate = input.reference.trim().is_empty();
    let placeholder;
    let input = if generate {
        placeholder = PartInput { reference: "AUTO".into(), ..input.clone() };
        &placeholder
    } else {
        input
    };
    let cleaned = validate_texts(input)?;
    require_price_permission(&actor, permissions::PRICES_SELL_EDIT, input.sell_price.unwrap_or(0) != 0)?;
    require_price_permission(&actor, permissions::PRICES_PURCHASE_VIEW, input.purchase_price.unwrap_or(0) != 0)?;
    if input.quantity.unwrap_or(0) < 0 {
        return Err(AppError::Validation("Le stock initial ne peut pas être négatif.".into()));
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let generated;
    let input = if generate {
        let reference = next_reference(
            &tx,
            clean(&input.category).as_deref(),
            clean(&input.brand).as_deref(),
            clean(&input.moto_brand).as_deref(),
        )?;
        generated = PartInput { reference, ..input.clone() };
        &generated
    } else {
        ensure_reference_free(&tx, &cleaned.reference, None)?;
        input
    };
    let vat_rate_id = resolve_vat_rate(&tx, input.vat_rate_id)?;
    let id = insert_part(&tx, actor.id, input, vat_rate_id, "Stock initial")?;
    save_supplier(&tx, &actor, id, &input.supplier, None)?;
    tx.commit()?;
    Ok(id)
}

/// Modifie une fiche. La quantité en stock n'est jamais modifiée ici.
pub fn update(conn: &mut Connection, session: Option<i64>, id: i64, input: &PartInput) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::PARTS_EDIT)?;
    let cleaned = validate_texts(input)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let before = fetch(&tx, id, true)?;
    ensure_reference_free(&tx, &cleaned.reference, Some(id))?;

    let old_purchase = before.purchase_price.unwrap_or(0);
    let new_sell = input.sell_price.unwrap_or(before.sell_price);
    let new_purchase = input.purchase_price.unwrap_or(old_purchase);
    require_price_permission(&actor, permissions::PRICES_SELL_EDIT, new_sell != before.sell_price)?;
    require_price_permission(&actor, permissions::PRICES_PURCHASE_VIEW, new_purchase != old_purchase)?;

    // Le taux actuel reste accepté même s'il a été désactivé depuis.
    let vat_rate_id = match input.vat_rate_id {
        Some(rate) if rate == before.vat_rate_id => rate,
        other => resolve_vat_rate(&tx, other.or(Some(before.vat_rate_id)))?,
    };
    let brand_id = match clean(&input.brand) {
        Some(name) => Some(catalog::find_or_create(&tx, catalog::Kind::Brand, &name)?),
        None => None,
    };
    let category_id = match clean(&input.category) {
        Some(name) => Some(catalog::find_or_create(&tx, catalog::Kind::Category, &name)?),
        None => None,
    };
    let moto_brand_id = match clean(&input.moto_brand) {
        Some(name) => Some(catalog::find_or_create(&tx, catalog::Kind::MotoBrand, &name)?),
        None => None,
    };

    tx.execute(
        "UPDATE parts SET reference = ?2, name = ?3, brand_id = ?4, category_id = ?5,
                compatible_models = ?6, purchase_price = ?7, sell_price = ?8, vat_rate_id = ?9,
                min_stock = ?10, location = ?11, barcode = ?12, moto_brand_id = ?13
         WHERE id = ?1",
        rusqlite::params![
            id,
            cleaned.reference,
            cleaned.name,
            brand_id,
            category_id,
            clean(&input.compatible_models),
            new_purchase,
            new_sell,
            vat_rate_id,
            input.min_stock,
            clean(&input.location),
            clean(&input.barcode),
            moto_brand_id,
        ],
    )?;

    save_supplier(&tx, &actor, id, &input.supplier, before.supplier_name.as_deref())?;

    // Les changements de prix sont des opérations sensibles : ils sont tracés.
    let mut changes = Vec::new();
    if new_sell != before.sell_price {
        changes.push(format!("prix de vente {} → {new_sell}", before.sell_price));
    }
    if new_purchase != old_purchase {
        changes.push(format!("prix d'achat {old_purchase} → {new_purchase}"));
    }
    if !changes.is_empty() {
        activity::record(
            &tx,
            Some(actor.id),
            "part.price_changed",
            &format!(
                "Pièce « {} » : {} (en plus petite unité de la devise)",
                before.reference,
                changes.join(" ; ")
            ),
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Désactive ou réactive une pièce. Une pièce désactivée reste dans
/// l'historique mais ne peut plus être vendue ni achetée.
pub fn set_active(conn: &mut Connection, session: Option<i64>, id: i64, active: bool) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::PARTS_DELETE)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let part = fetch(&tx, id, false)?;
    if part.active == active {
        return Ok(());
    }
    tx.execute("UPDATE parts SET active = ?2 WHERE id = ?1", rusqlite::params![id, active])?;
    activity::record(
        &tx,
        Some(actor.id),
        if active { "part.activated" } else { "part.deactivated" },
        &format!(
            "Pièce « {} » ({}) {}",
            part.reference,
            part.name,
            if active { "réactivée" } else { "désactivée" }
        ),
    )?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_parts(state: State<'_, AppState>, query: PartQuery) -> AppResult<PartPage> {
    let conn = state.conn()?;
    search(&conn, state.session_user(), &query)
}

#[tauri::command]
pub fn get_part(state: State<'_, AppState>, id: i64) -> AppResult<Part> {
    let conn = state.conn()?;
    get(&conn, state.session_user(), id)
}

#[tauri::command]
pub fn list_vat_options(state: State<'_, AppState>) -> AppResult<Vec<VatOption>> {
    let conn = state.conn()?;
    vat_options(&conn, state.session_user())
}

/// Aperçu de la référence qui sera générée pour une nouvelle pièce.
#[tauri::command]
pub fn next_part_reference(
    state: State<'_, AppState>,
    category: Option<String>,
    brand: Option<String>,
    moto_brand: Option<String>,
) -> AppResult<String> {
    let conn = state.conn()?;
    session::authorize(&conn, state.session_user(), permissions::PARTS_EDIT)?;
    next_reference(&conn, category.as_deref(), brand.as_deref(), moto_brand.as_deref())
}

#[tauri::command]
pub fn create_part(state: State<'_, AppState>, input: PartInput) -> AppResult<i64> {
    let mut conn = state.conn()?;
    create(&mut conn, state.session_user(), &input)
}

#[tauri::command]
pub fn update_part(state: State<'_, AppState>, id: i64, input: PartInput) -> AppResult<()> {
    let mut conn = state.conn()?;
    update(&mut conn, state.session_user(), id, &input)
}

#[tauri::command]
pub fn set_part_active(state: State<'_, AppState>, id: i64, active: bool) -> AppResult<()> {
    let mut conn = state.conn()?;
    set_active(&mut conn, state.session_user(), id, active)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use std::time::Instant;

    #[test]
    fn a_part_carries_its_supplier() {
        use crate::commands::purchases::{self, PurchaseInput, PurchaseItemInput};
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        t.add_rate("Normal", 19.0);
        let id = create(&mut t.conn, owner, &PartInput { supplier: Some(" Moto Sud ".into()), ..input("R1", "P") }).unwrap();
        let name = |t: &TestDb| get(&t.conn, owner, id).unwrap().supplier_name;
        assert_eq!(name(&t).as_deref(), Some("Moto Sud"));

        // Même nom : pas de doublon ; champ absent : inchangé ; vide : retiré.
        update(&mut t.conn, owner, id, &PartInput { supplier: Some("moto sud".into()), ..input("R1", "P") }).unwrap();
        assert_eq!(t.count("SELECT COUNT(*) FROM suppliers"), 1);
        update(&mut t.conn, owner, id, &input("R1", "P")).unwrap();
        assert_eq!(name(&t).as_deref(), Some("Moto Sud"));
        update(&mut t.conn, owner, id, &PartInput { supplier: Some("".into()), ..input("R1", "P") }).unwrap();
        assert_eq!(name(&t), None);

        // Un achat fixe le fournisseur de la pièce.
        let supplier_id = t.count("SELECT id FROM suppliers");
        purchases::create(
            &mut t.conn,
            owner,
            &PurchaseInput {
                supplier_id,
                date: None,
                items: vec![PurchaseItemInput { part_id: id, quantity: 1, unit_purchase_price: 5 }],
                update_part_prices: false,
            },
        )
        .unwrap();
        assert_eq!(name(&t).as_deref(), Some("Moto Sud"));

        // Un vendeur ne voit pas le fournisseur et ne peut pas chercher par son nom.
        let seller = Some(t.add_user("vendeur", "Vendeur"));
        assert_eq!(get(&t.conn, seller, id).unwrap().supplier_name, None);
        let by_supplier = PartQuery { search: Some("sud".into()), ..Default::default() };
        assert_eq!(search(&t.conn, owner, &by_supplier).unwrap().total, 1);
        assert_eq!(search(&t.conn, seller, &by_supplier).unwrap().total, 0);
    }

    fn input(reference: &str, name: &str) -> PartInput {
        PartInput { reference: reference.into(), name: name.into(), ..Default::default() }
    }

    fn query(search: &str) -> PartQuery {
        PartQuery { search: Some(search.into()), ..Default::default() }
    }

    #[test]
    fn owner_creates_a_part_with_default_vat_and_initial_stock() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let id = create(
            &mut t.conn,
            Some(t.owner),
            &PartInput {
                brand: Some(" NGK ".into()),
                category: Some("Allumage".into()),
                compatible_models: Some("Yamaha YBR 125".into()),
                purchase_price: Some(6_000),
                sell_price: Some(12_500),
                quantity: Some(10),
                min_stock: 3,
                location: Some("A-12".into()),
                barcode: Some("  ".into()),
                ..input(" BG-CR7 ", " Bougie CR7HSA ")
            },
        )
        .unwrap();

        let part = get(&t.conn, Some(t.owner), id).unwrap();
        assert_eq!(part.reference, "BG-CR7");
        assert_eq!(part.name, "Bougie CR7HSA");
        assert_eq!(part.brand_name.as_deref(), Some("NGK"));
        assert_eq!(part.category_name.as_deref(), Some("Allumage"));
        assert_eq!(part.vat_rate_id, rate);
        assert_eq!(part.vat_rate_percent, 19.0);
        assert_eq!((part.purchase_price, part.sell_price, part.quantity), (Some(6_000), 12_500, 10));
        assert_eq!(part.barcode, None);
        assert!(part.active);

        // Le stock initial est tracé par un mouvement.
        let (kind, quantity, reason): (String, i64, String) = t
            .conn
            .query_row("SELECT type, quantity, reason FROM stock_movements WHERE part_id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!((kind.as_str(), quantity, reason.as_str()), ("adjustment", 10, "Stock initial"));
    }

    #[test]
    fn reference_is_generated_from_category_brand_and_moto_brand() {
        let mut t = TestDb::new();
        t.add_rate("Normal", 19.0);
        let owner = Some(t.owner);
        let new_part = |t: &mut TestDb, category: &str, brand: &str, moto: &str| {
            let id = create(
                &mut t.conn,
                owner,
                &PartInput {
                    category: Some(category.into()),
                    brand: Some(brand.into()),
                    moto_brand: Some(moto.into()),
                    ..input("", "Pièce")
                },
            )
            .unwrap();
            get(&t.conn, owner, id).unwrap()
        };
        let first = new_part(&mut t, "Freinage", "Brembo", "Yamaha");
        assert_eq!(first.reference, "FBY-0001");
        assert_eq!(first.moto_brand_name.as_deref(), Some("Yamaha"));
        assert_eq!(new_part(&mut t, "freinage", "brembo", "yamaha").reference, "FBY-0002");
        assert_eq!(new_part(&mut t, "Éclairage", "Osram", "Honda").reference, "EOH-0001");
        assert_eq!(next_reference(&t.conn, None, None, None).unwrap(), "XXX-0001");
        assert_eq!(next_reference(&t.conn, Some("Freinage"), Some("Brembo"), Some("Yamaha")).unwrap(), "FBY-0003");

        // La recherche trouve aussi par catégorie et par marque de moto.
        let found = search(&t.conn, owner, &query("freinage")).unwrap();
        assert_eq!(found.total, 2);
        assert_eq!(search(&t.conn, owner, &query("honda")).unwrap().total, 1);
    }

    #[test]
    fn invalid_parts_are_rejected() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        // Sans aucun taux de TVA, impossible de créer une pièce : rien n'est codé en dur.
        let e = create(&mut t.conn, owner, &input("R1", "Pièce")).unwrap_err();
        assert!(e.to_string().contains("taux de TVA"));

        let rate = t.add_rate("Normal", 19.0);
        assert!(create(&mut t.conn, owner, &input(&"R".repeat(61), "Pièce")).is_err());
        assert!(create(&mut t.conn, owner, &input("R1", "  ")).is_err());
        assert!(create(&mut t.conn, owner, &PartInput { sell_price: Some(-1), ..input("R1", "P") }).is_err());
        assert!(create(&mut t.conn, owner, &PartInput { quantity: Some(-5), ..input("R1", "P") }).is_err());
        assert!(create(&mut t.conn, owner, &PartInput { vat_rate_id: Some(999), ..input("R1", "P") }).is_err());

        create(&mut t.conn, owner, &input("R1", "Pièce")).unwrap();
        assert!(create(&mut t.conn, owner, &input("R1", "Autre")).is_err(), "référence en double");

        t.conn.execute("UPDATE vat_rates SET active = 0, is_default = 0 WHERE id = ?1", [rate]).unwrap();
        assert!(create(&mut t.conn, owner, &PartInput { vat_rate_id: Some(rate), ..input("R2", "P") }).is_err());
        assert_eq!(t.count("SELECT COUNT(*) FROM parts"), 1);
    }

    /// Validation de l'étape 2, sur la vraie commande : un profil sans
    /// `parts.edit` ne peut pas modifier une pièce, même par appel direct.
    #[test]
    fn profile_without_parts_edit_cannot_modify_a_part() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let part = t.add_part("R1", "Plaquettes", rate, 5, 10_000, 6_000);
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));

        assert!(matches!(update(&mut t.conn, vendeur, part, &input("R1", "Piraté")), Err(AppError::Forbidden(_))));
        assert!(matches!(create(&mut t.conn, vendeur, &input("R2", "Piraté")), Err(AppError::Forbidden(_))));
        assert!(matches!(set_active(&mut t.conn, vendeur, part, false), Err(AppError::Forbidden(_))));
        assert!(search(&t.conn, None, &PartQuery::default()).is_err());

        let unchanged = get(&t.conn, vendeur, part).unwrap();
        assert_eq!(unchanged.name, "Plaquettes");
        assert!(unchanged.active);
    }

    /// Critère d'acceptation : sans la permission, le prix d'achat n'est jamais renvoyé.
    #[test]
    fn purchase_price_is_hidden_without_the_permission() {
        let t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let part = t.add_part("R1", "Plaquettes", rate, 5, 10_000, 6_000);
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));

        assert_eq!(get(&t.conn, vendeur, part).unwrap().purchase_price, None);
        let page = search(&t.conn, vendeur, &PartQuery::default()).unwrap();
        assert!(page.items.iter().all(|p| p.purchase_price.is_none()));
        assert_eq!(page.items[0].sell_price, 10_000);

        assert_eq!(get(&t.conn, Some(t.owner), part).unwrap().purchase_price, Some(6_000));
    }

    #[test]
    fn prices_need_their_own_permissions() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let part = t.add_part("R1", "Plaquettes", rate, 5, 10_000, 6_000);
        // Le Magasinier a parts.edit, mais ni prices.sell.edit ni prices.purchase.view.
        let magasinier = Some(t.add_user("magasinier1", "Magasinier"));

        assert!(matches!(
            update(&mut t.conn, magasinier, part, &PartInput { sell_price: Some(1), ..input("R1", "Plaquettes") }),
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            update(&mut t.conn, magasinier, part, &PartInput { purchase_price: Some(1), ..input("R1", "Plaquettes") }),
            Err(AppError::Forbidden(_))
        ));
        assert!(create(&mut t.conn, magasinier, &PartInput { sell_price: Some(500), ..input("R2", "P") }).is_err());

        // Sans toucher aux prix, il modifie la fiche et crée des pièces (prix à 0).
        update(&mut t.conn, magasinier, part, &PartInput { location: Some("B-3".into()), ..input("R1", "Plaquettes AV") })
            .unwrap();
        create(&mut t.conn, magasinier, &input("R2", "Disque")).unwrap();

        let after = get(&t.conn, Some(t.owner), part).unwrap();
        assert_eq!(after.name, "Plaquettes AV");
        assert_eq!(after.location.as_deref(), Some("B-3"));
        assert_eq!((after.sell_price, after.purchase_price), (10_000, Some(6_000)));
    }

    #[test]
    fn update_never_changes_stock_and_logs_price_changes() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let part = t.add_part("R1", "Plaquettes", rate, 5, 10_000, 6_000);

        update(
            &mut t.conn,
            Some(t.owner),
            part,
            &PartInput { sell_price: Some(11_000), quantity: Some(999), brand: Some("Brembo".into()), ..input("R1", "Plaquettes") },
        )
        .unwrap();

        let after = get(&t.conn, Some(t.owner), part).unwrap();
        assert_eq!(after.quantity, 5, "le stock ne bouge que par mouvement");
        assert_eq!(after.sell_price, 11_000);
        assert_eq!(after.brand_name.as_deref(), Some("Brembo"));
        let details: String = t
            .conn
            .query_row("SELECT details FROM activity_log WHERE action = 'part.price_changed'", [], |r| r.get(0))
            .unwrap();
        assert!(details.contains("10000 → 11000"));

        // Sans changement de prix : rien de plus dans le journal.
        update(&mut t.conn, Some(t.owner), part, &input("R1", "Plaquettes avant")).unwrap();
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'part.price_changed'"), 1);
    }

    #[test]
    fn deactivated_parts_are_hidden_by_default() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let part = t.add_part("R1", "Plaquettes", rate, 5, 10_000, 6_000);
        set_active(&mut t.conn, Some(t.owner), part, false).unwrap();

        assert_eq!(search(&t.conn, Some(t.owner), &PartQuery::default()).unwrap().total, 0);
        let all = PartQuery { include_inactive: true, ..Default::default() };
        assert_eq!(search(&t.conn, Some(t.owner), &all).unwrap().total, 1);
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'part.deactivated'"), 1);
    }

    #[test]
    fn search_matches_reference_name_brand_model_and_barcode() {
        let mut t = TestDb::new();
        t.add_rate("Normal", 19.0);
        let owner = Some(t.owner);
        for (reference, name, brand, models, barcode) in [
            ("BG-CR7", "Bougie CR7HSA", "NGK", "Yamaha YBR 125", "111"),
            ("PL-AV01", "Plaquettes avant", "Brembo", "Honda CBR 600", "222"),
            ("FH-100", "Filtre à huile", "Hiflo", "Yamaha MT-07, Honda CB500", "333"),
        ] {
            create(
                &mut t.conn,
                owner,
                &PartInput {
                    brand: Some(brand.into()),
                    compatible_models: Some(models.into()),
                    barcode: Some(barcode.into()),
                    ..input(reference, name)
                },
            )
            .unwrap();
        }
        let refs = |q: &str| -> Vec<String> {
            search(&t.conn, owner, &query(q)).unwrap().items.into_iter().map(|p| p.reference).collect()
        };

        assert_eq!(refs("pl-av"), vec!["PL-AV01"]);
        assert_eq!(refs("bougie"), vec!["BG-CR7"]);
        assert_eq!(refs("brembo"), vec!["PL-AV01"]);
        assert_eq!(refs("yamaha"), vec!["BG-CR7", "FH-100"]);
        assert_eq!(refs("333"), vec!["FH-100"]);
        // Plusieurs mots : tous doivent correspondre.
        assert_eq!(refs("honda filtre"), vec!["FH-100"]);
        assert!(refs("honda bougie").is_empty());
        // Les caractères spéciaux de LIKE sont pris au pied de la lettre.
        assert!(refs("%").is_empty());
        assert_eq!(refs("").len(), 3);
    }

    #[test]
    fn filters_by_category_brand_and_stock_state() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let owner = Some(t.owner);
        let normal = t.add_part("N", "Normal", rate, 10, 0, 0);
        let low = t.add_part("L", "Faible", rate, 2, 0, 0);
        let at_threshold = t.add_part("S", "Au seuil", rate, 3, 0, 0);
        let out = t.add_part("O", "Rupture", rate, 0, 0, 0);
        t.conn.execute("UPDATE parts SET min_stock = 3", []).unwrap();
        update(&mut t.conn, owner, normal, &PartInput { min_stock: 3, category: Some("Moteur".into()), brand: Some("NGK".into()), ..input("N", "Normal") }).unwrap();

        let ids = |q: PartQuery| -> Vec<i64> {
            let mut ids: Vec<i64> = search(&t.conn, owner, &q).unwrap().items.into_iter().map(|p| p.id).collect();
            ids.sort_unstable();
            ids
        };
        let state = |s: &str| PartQuery { stock_state: Some(s.into()), ..Default::default() };
        assert_eq!(ids(state("normal")), vec![normal]);
        assert_eq!(ids(state("low")), vec![low, at_threshold]);
        assert_eq!(ids(state("out")), vec![out]);
        assert!(search(&t.conn, owner, &state("bizarre")).is_err());

        let category: i64 = t.conn.query_row("SELECT id FROM categories", [], |r| r.get(0)).unwrap();
        let brand: i64 = t.conn.query_row("SELECT id FROM brands", [], |r| r.get(0)).unwrap();
        assert_eq!(ids(PartQuery { category_id: Some(category), ..Default::default() }), vec![normal]);
        assert_eq!(ids(PartQuery { brand_id: Some(brand), ..Default::default() }), vec![normal]);
    }

    #[test]
    fn results_are_paginated() {
        let t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        for i in 0..25 {
            t.add_part(&format!("R{i:02}"), &format!("Pièce {i:02}"), rate, 1, 0, 0);
        }
        let page = |n: i64| {
            search(&t.conn, Some(t.owner), &PartQuery { page: Some(n), page_size: Some(10), ..Default::default() }).unwrap()
        };
        assert_eq!(page(1).total, 25);
        assert_eq!(page(1).items.len(), 10);
        assert_eq!(page(3).items.len(), 5);
        assert_eq!(page(1).items[0].reference, "R00");
        assert_eq!(page(3).items[4].reference, "R24");
        assert!(page(4).items.is_empty());
    }

    /// Validation de l'étape 4 : recherche en moins de 300 ms sur 50 000 pièces.
    #[test]
    fn search_is_fast_on_fifty_thousand_parts() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        let tx = t.conn.transaction().unwrap();
        {
            tx.execute_batch(
                "INSERT INTO brands (name) VALUES ('Yamaha'), ('Honda'), ('Suzuki'), ('Kawasaki'), ('NGK');",
            )
            .unwrap();
            let mut stmt = tx
                .prepare(
                    "INSERT INTO parts (reference, name, brand_id, compatible_models, sell_price, vat_rate_id, quantity, barcode)
                     VALUES (?1, ?2, ?3, ?4, 10000, ?5, ?6, ?7)",
                )
                .unwrap();
            let kinds = ["Bougie", "Plaquettes de frein", "Filtre à huile", "Chaîne", "Pneu arrière", "Câble d'embrayage", "Rétroviseur"];
            let models = ["YBR 125", "CBR 600", "MT-07", "GSX-R 750", "Z900", "CB500", "XT 660"];
            for i in 0..50_000_i64 {
                stmt.execute(rusqlite::params![
                    format!("REF-{i:06}"),
                    format!("{} modèle {i}", kinds[(i % 7) as usize]),
                    (i % 5) + 1,
                    format!("{}, {}", models[(i % 7) as usize], models[((i / 7) % 7) as usize]),
                    rate,
                    i % 20,
                    format!("613{i:010}"),
                ])
                .unwrap();
            }
        }
        tx.commit().unwrap();
        assert_eq!(t.count("SELECT COUNT(*) FROM parts"), 50_000);

        let owner = Some(t.owner);
        let cases = [
            ("", 50_000),
            ("REF-049999", 1),
            ("plaquettes", 7_143),
            ("6130000012345", 1),
            ("6130000012345", 1),
            ("introuvable", 0),
        ];
        for (text, expected) in cases {
            // Meilleur de cinq essais : on mesure la recherche, pas la charge de la
            // machine pendant que les autres tests tournent en parallèle.
            let mut elapsed = std::time::Duration::MAX;
            for _ in 0..5 {
                let started = Instant::now();
                let page = search(&t.conn, owner, &query(text)).unwrap();
                elapsed = elapsed.min(started.elapsed());
                assert_eq!(page.total, expected, "recherche « {text} »");
                assert!(page.items.len() <= 50);
            }
            println!("recherche « {text} » : {} ms", elapsed.as_millis());
            assert!(
                elapsed.as_millis() < 300,
                "recherche « {text} » : {} ms (limite : 300 ms)",
                elapsed.as_millis()
            );
        }
    }
}
