//! Gestion des taux de TVA (section 14). Aucun taux n'est codé en dur : tout
//! vient de la table `vat_rates`, que le propriétaire remplit lui-même.
//!
//! Chaque fonction vérifie la session et la permission `settings.vat`.
//!
//! Les ventes copient le taux dans `sale_items.vat_rate_percent` : modifier
//! un taux ici ne touche donc jamais une facture déjà émise.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::activity;
use crate::auth::{permissions, session};
use crate::error::{AppError, AppResult};
use crate::services::vat::{percent_to_hundredths, round_percent};
use crate::state::AppState;

const MAX_NAME_LENGTH: usize = 50;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VatRate {
    pub id: i64,
    pub name: String,
    pub rate_percent: f64,
    pub is_default: bool,
    pub active: bool,
    /// Nombre de pièces rattachées à ce taux.
    pub part_count: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VatRateInput {
    pub name: String,
    pub rate_percent: f64,
}

struct Row {
    name: String,
    rate_percent: f64,
    is_default: bool,
    active: bool,
}

fn fetch_row(conn: &Connection, id: i64) -> AppResult<Row> {
    conn.query_row(
        "SELECT name, rate_percent, is_default, active FROM vat_rates WHERE id = ?1",
        [id],
        |r| {
            Ok(Row {
                name: r.get(0)?,
                rate_percent: r.get(1)?,
                is_default: r.get::<_, i64>(2)? != 0,
                active: r.get::<_, i64>(3)? != 0,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::Validation("Taux de TVA introuvable.".into()))
}

fn part_count(conn: &Connection, id: i64) -> AppResult<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM parts WHERE vat_rate_id = ?1", [id], |r| r.get(0))?)
}

/// Nettoie et valide la saisie : nom non vide, taux entre 0 et 100, deux décimales.
fn validate(input: &VatRateInput) -> AppResult<(String, f64)> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_LENGTH {
        return Err(AppError::Validation(format!(
            "Le nom du taux doit contenir entre 1 et {MAX_NAME_LENGTH} caractères."
        )));
    }
    if !input.rate_percent.is_finite() || !(0.0..=100.0).contains(&input.rate_percent) {
        return Err(AppError::Validation(
            "Le taux doit être compris entre 0 et 100 %.".into(),
        ));
    }
    Ok((name.to_string(), round_percent(input.rate_percent)))
}

fn make_default(tx: &Transaction, id: i64) -> AppResult<()> {
    tx.execute("UPDATE vat_rates SET is_default = (id = ?1)", [id])?;
    Ok(())
}

pub fn list(conn: &Connection, session: Option<i64>) -> AppResult<Vec<VatRate>> {
    session::authorize(conn, session, permissions::SETTINGS_VAT)?;
    let mut stmt = conn.prepare(
        "SELECT v.id, v.name, v.rate_percent, v.is_default, v.active,
                (SELECT COUNT(*) FROM parts p WHERE p.vat_rate_id = v.id)
         FROM vat_rates v ORDER BY v.active DESC, v.rate_percent DESC, v.name COLLATE NOCASE",
    )?;
    let rates = stmt
        .query_map([], |r| {
            Ok(VatRate {
                id: r.get(0)?,
                name: r.get(1)?,
                rate_percent: r.get(2)?,
                is_default: r.get::<_, i64>(3)? != 0,
                active: r.get::<_, i64>(4)? != 0,
                part_count: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rates)
}

/// Ajoute un taux. S'il n'existe encore aucun taux par défaut, il le devient.
pub fn create(conn: &mut Connection, session: Option<i64>, input: &VatRateInput) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::SETTINGS_VAT)?;
    let (name, rate) = validate(input)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let has_default: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM vat_rates WHERE is_default = 1 AND active = 1)",
        [],
        |r| r.get(0),
    )?;
    tx.execute(
        "INSERT INTO vat_rates (name, rate_percent) VALUES (?1, ?2)",
        rusqlite::params![name, rate],
    )?;
    let id = tx.last_insert_rowid();
    if !has_default {
        make_default(&tx, id)?;
    }
    activity::record(
        &tx,
        Some(actor.id),
        "vat.created",
        &format!(
            "Taux de TVA « {name} » créé : {rate} %{}",
            if has_default { "" } else { " (taux par défaut)" }
        ),
    )?;
    tx.commit()?;
    Ok(id)
}

/// Modifie un taux.
///
/// Si le pourcentage change alors que des pièces utilisent ce taux :
///  * `apply_to_parts = true`  : le taux est modifié sur place, toutes ces
///    pièces passent au nouveau pourcentage ;
///  * `apply_to_parts = false` : l'ancien taux est conservé tel quel pour ces
///    pièces, et un nouveau taux est créé à côté (il reprend le rôle de taux
///    par défaut si l'ancien l'était).
///
/// Dans tous les cas, les ventes passées gardent le taux copié au moment de la vente.
/// Renvoie l'identifiant du taux qui porte les nouvelles valeurs.
pub fn update(
    conn: &mut Connection,
    session: Option<i64>,
    id: i64,
    input: &VatRateInput,
    apply_to_parts: bool,
) -> AppResult<i64> {
    let actor = session::authorize(conn, session, permissions::SETTINGS_VAT)?;
    let (name, rate) = validate(input)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let before = fetch_row(&tx, id)?;
    let parts = part_count(&tx, id)?;
    let rate_changes = percent_to_hundredths(before.rate_percent) != percent_to_hundredths(rate);

    if rate_changes && parts > 0 && !apply_to_parts {
        tx.execute(
            "INSERT INTO vat_rates (name, rate_percent) VALUES (?1, ?2)",
            rusqlite::params![name, rate],
        )?;
        let new_id = tx.last_insert_rowid();
        if before.is_default {
            make_default(&tx, new_id)?;
        }
        activity::record(
            &tx,
            Some(actor.id),
            "vat.updated",
            &format!(
                "Nouveau taux « {name} » : {rate} % ; l'ancien taux « {} » ({} %) est conservé \
                 pour les {parts} pièce(s) qui l'utilisent",
                before.name, before.rate_percent
            ),
        )?;
        tx.commit()?;
        return Ok(new_id);
    }

    tx.execute(
        "UPDATE vat_rates SET name = ?2, rate_percent = ?3 WHERE id = ?1",
        rusqlite::params![id, name, rate],
    )?;
    activity::record(
        &tx,
        Some(actor.id),
        "vat.updated",
        &format!(
            "Taux de TVA « {} » (nom : « {name} ») : ancien taux {} % → nouveau taux {rate} % ; \
             {} pièce(s) concernée(s)",
            before.name,
            before.rate_percent,
            if rate_changes { parts } else { 0 }
        ),
    )?;
    tx.commit()?;
    Ok(id)
}

/// Marque un taux comme taux par défaut (un seul à la fois).
pub fn set_default(conn: &mut Connection, session: Option<i64>, id: i64) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::SETTINGS_VAT)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rate = fetch_row(&tx, id)?;
    if !rate.active {
        return Err(AppError::Validation(
            "Un taux désactivé ne peut pas être le taux par défaut.".into(),
        ));
    }
    if rate.is_default {
        return Ok(());
    }
    make_default(&tx, id)?;
    activity::record(
        &tx,
        Some(actor.id),
        "vat.default_changed",
        &format!("Taux par défaut : « {} » ({} %)", rate.name, rate.rate_percent),
    )?;
    tx.commit()?;
    Ok(())
}

/// Active ou désactive un taux. Un taux désactivé reste appliqué aux pièces
/// qui l'utilisent déjà, mais ne peut plus être choisi.
pub fn set_active(conn: &mut Connection, session: Option<i64>, id: i64, active: bool) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::SETTINGS_VAT)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rate = fetch_row(&tx, id)?;
    if rate.active == active {
        return Ok(());
    }
    if !active && rate.is_default {
        return Err(AppError::Validation(
            "Ce taux est le taux par défaut. Choisissez d'abord un autre taux par défaut.".into(),
        ));
    }
    tx.execute("UPDATE vat_rates SET active = ?2 WHERE id = ?1", rusqlite::params![id, active])?;
    activity::record(
        &tx,
        Some(actor.id),
        if active { "vat.activated" } else { "vat.deactivated" },
        &format!(
            "Taux de TVA « {} » ({} %) {}",
            rate.name,
            rate.rate_percent,
            if active { "réactivé" } else { "désactivé" }
        ),
    )?;
    tx.commit()?;
    Ok(())
}

/// Pourcentage du taux unique (le taux par défaut), ou `None` s'il n'y en a pas encore.
pub fn single_rate(conn: &Connection, session: Option<i64>) -> AppResult<Option<f64>> {
    session::authorize(conn, session, permissions::SETTINGS_VAT)?;
    Ok(conn
        .query_row(
            "SELECT rate_percent FROM vat_rates WHERE is_default = 1 AND active = 1",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

/// Fixe le taux de TVA unique du magasin, en pourcentage. Il s'applique à
/// toutes les pièces ; les autres taux sont désactivés. Les factures déjà
/// émises gardent le taux copié au moment de la vente.
pub fn set_single_rate(conn: &mut Connection, session: Option<i64>, percent: f64) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::SETTINGS_VAT)?;
    let (_, rate) = validate(&VatRateInput { name: "TVA".into(), rate_percent: percent })?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current: Option<(i64, f64)> = tx
        .query_row(
            "SELECT id, rate_percent FROM vat_rates WHERE is_default = 1 AND active = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let id = match current {
        Some((id, _)) => {
            tx.execute(
                "UPDATE vat_rates SET name = 'TVA', rate_percent = ?2 WHERE id = ?1",
                rusqlite::params![id, rate],
            )?;
            id
        }
        None => {
            tx.execute("INSERT INTO vat_rates (name, rate_percent) VALUES ('TVA', ?1)", [rate])?;
            let id = tx.last_insert_rowid();
            make_default(&tx, id)?;
            id
        }
    };
    let moved = tx.execute("UPDATE parts SET vat_rate_id = ?1 WHERE vat_rate_id <> ?1", [id])?;
    tx.execute("UPDATE vat_rates SET active = 0 WHERE id <> ?1", [id])?;
    activity::record(
        &tx,
        Some(actor.id),
        "vat.updated",
        &format!(
            "Taux de TVA unique : {} → {rate} % ; appliqué à toutes les pièces ({moved} pièce(s) changée(s) de taux)",
            current.map(|(_, old)| format!("{old} %")).unwrap_or_else(|| "aucun".into())
        ),
    )?;
    tx.commit()?;
    Ok(())
}

/// Supprime un taux, seulement si aucune pièce ne lui est rattachée.
pub fn delete(conn: &mut Connection, session: Option<i64>, id: i64) -> AppResult<()> {
    let actor = session::authorize(conn, session, permissions::SETTINGS_VAT)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rate = fetch_row(&tx, id)?;
    let parts = part_count(&tx, id)?;
    if parts > 0 {
        return Err(AppError::Validation(format!(
            "Ce taux est utilisé par {parts} pièce(s) : il ne peut pas être supprimé. \
             Vous pouvez le désactiver."
        )));
    }
    let others: i64 =
        tx.query_row("SELECT COUNT(*) FROM vat_rates WHERE id <> ?1", [id], |r| r.get(0))?;
    if rate.is_default && others > 0 {
        return Err(AppError::Validation(
            "Ce taux est le taux par défaut. Choisissez d'abord un autre taux par défaut.".into(),
        ));
    }
    tx.execute("DELETE FROM vat_rates WHERE id = ?1", [id])?;
    activity::record(
        &tx,
        Some(actor.id),
        "vat.deleted",
        &format!("Taux de TVA « {} » ({} %) supprimé", rate.name, rate.rate_percent),
    )?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_vat_percent(state: State<'_, AppState>) -> AppResult<Option<f64>> {
    let conn = state.conn()?;
    single_rate(&conn, state.session_user())
}

#[tauri::command]
pub fn set_vat_percent(state: State<'_, AppState>, percent: f64) -> AppResult<()> {
    let mut conn = state.conn()?;
    set_single_rate(&mut conn, state.session_user(), percent)
}

#[tauri::command]
pub fn list_vat_rates(state: State<'_, AppState>) -> AppResult<Vec<VatRate>> {
    let conn = state.conn()?;
    list(&conn, state.session_user())
}

#[tauri::command]
pub fn create_vat_rate(state: State<'_, AppState>, input: VatRateInput) -> AppResult<i64> {
    let mut conn = state.conn()?;
    create(&mut conn, state.session_user(), &input)
}

#[tauri::command]
pub fn update_vat_rate(
    state: State<'_, AppState>,
    id: i64,
    input: VatRateInput,
    apply_to_parts: bool,
) -> AppResult<i64> {
    let mut conn = state.conn()?;
    update(&mut conn, state.session_user(), id, &input, apply_to_parts)
}

#[tauri::command]
pub fn set_default_vat_rate(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let mut conn = state.conn()?;
    set_default(&mut conn, state.session_user(), id)
}

#[tauri::command]
pub fn set_vat_rate_active(state: State<'_, AppState>, id: i64, active: bool) -> AppResult<()> {
    let mut conn = state.conn()?;
    set_active(&mut conn, state.session_user(), id, active)
}

#[tauri::command]
pub fn delete_vat_rate(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let mut conn = state.conn()?;
    delete(&mut conn, state.session_user(), id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    fn input(name: &str, rate: f64) -> VatRateInput {
        VatRateInput { name: name.into(), rate_percent: rate }
    }

    fn find(t: &TestDb, id: i64) -> VatRate {
        list(&t.conn, Some(t.owner)).unwrap().into_iter().find(|r| r.id == id).unwrap()
    }

    fn add_part(t: &TestDb, reference: &str, rate_id: i64) -> i64 {
        t.conn
            .execute(
                "INSERT INTO parts (reference, name, sell_price, vat_rate_id) VALUES (?1, 'Pièce', 10000, ?2)",
                rusqlite::params![reference, rate_id],
            )
            .unwrap();
        t.conn.last_insert_rowid()
    }

    #[test]
    fn no_rate_exists_until_the_owner_creates_one() {
        let t = TestDb::new();
        assert!(list(&t.conn, Some(t.owner)).unwrap().is_empty());
    }

    /// Critère 14.3 : sans `settings.vat`, toutes les commandes TVA sont refusées.
    #[test]
    fn seller_without_settings_vat_is_refused_everywhere() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let id = create(&mut t.conn, owner, &input("Normal", 19.0)).unwrap();
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));

        assert!(matches!(list(&t.conn, vendeur), Err(AppError::Forbidden(_))));
        assert!(matches!(create(&mut t.conn, vendeur, &input("Pirate", 0.0)), Err(AppError::Forbidden(_))));
        assert!(matches!(update(&mut t.conn, vendeur, id, &input("Normal", 0.0), true), Err(AppError::Forbidden(_))));
        assert!(set_default(&mut t.conn, vendeur, id).is_err());
        assert!(set_active(&mut t.conn, vendeur, id, false).is_err());
        assert!(delete(&mut t.conn, vendeur, id).is_err());
        assert!(create(&mut t.conn, None, &input("Pirate", 0.0)).is_err());

        assert_eq!(find(&t, id).rate_percent, 19.0);
        assert_eq!(t.count("SELECT COUNT(*) FROM vat_rates"), 1);
    }

    #[test]
    fn settings_vat_can_be_delegated_to_another_profile() {
        let mut t = TestDb::new();
        let comptable = t.add_user("comptable", "Vendeur");
        t.conn
            .execute(
                "INSERT INTO profile_permissions (profile_id, permission)
                 SELECT id, 'settings.vat' FROM profiles WHERE name = 'Vendeur'",
                [],
            )
            .unwrap();
        assert!(create(&mut t.conn, Some(comptable), &input("Réduit", 7.0)).is_ok());
    }

    #[test]
    fn first_rate_becomes_default_and_only_one_default_exists() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let normal = create(&mut t.conn, owner, &input("  Normal  ", 19.0)).unwrap();
        let reduced = create(&mut t.conn, owner, &input("Réduit", 7.0)).unwrap();
        let exempt = create(&mut t.conn, owner, &input("Exonéré", 0.0)).unwrap();

        assert_eq!(find(&t, normal).name, "Normal");
        assert!(find(&t, normal).is_default);
        assert!(!find(&t, reduced).is_default);
        assert_eq!(find(&t, exempt).rate_percent, 0.0);

        set_default(&mut t.conn, owner, reduced).unwrap();
        assert!(find(&t, reduced).is_default);
        assert_eq!(t.count("SELECT COUNT(*) FROM vat_rates WHERE is_default = 1"), 1);
    }

    #[test]
    fn invalid_rates_are_rejected_and_two_decimals_are_kept() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        assert!(create(&mut t.conn, owner, &input("", 19.0)).is_err());
        assert!(create(&mut t.conn, owner, &input("Trop", 100.01)).is_err());
        assert!(create(&mut t.conn, owner, &input("Négatif", -1.0)).is_err());
        assert!(create(&mut t.conn, owner, &input("NaN", f64::NAN)).is_err());
        assert_eq!(t.count("SELECT COUNT(*) FROM vat_rates"), 0);

        let id = create(&mut t.conn, owner, &input("Précis", 5.556)).unwrap();
        assert_eq!(find(&t, id).rate_percent, 5.56);
        assert!(create(&mut t.conn, owner, &input("Plein", 100.0)).is_ok());
    }

    /// Validation de l'étape 3 et critère 14.3 : passer le taux de 19 % à 7 %
    /// n'altère aucune facture passée.
    #[test]
    fn changing_a_rate_never_alters_past_sales() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let rate = create(&mut t.conn, owner, &input("Normal", 19.0)).unwrap();
        let part = add_part(&t, "REF1", rate);
        t.conn
            .execute(
                "INSERT INTO sales (invoice_number, date, total_ht, total_vat, total_ttc, payment_method, user_id)
                 VALUES ('F-0001', '2026-11-01T10:00:00Z', 10000, 1900, 11900, 'especes', ?1)",
                [t.owner],
            )
            .unwrap();
        t.conn
            .execute(
                "INSERT INTO sale_items (sale_id, part_id, quantity, unit_price_ht, vat_rate_percent, vat_amount, unit_purchase_price)
                 VALUES (1, ?1, 1, 10000, 19, 1900, 6000)",
                [part],
            )
            .unwrap();
        let snapshot = |t: &TestDb| -> (i64, i64, i64, f64, i64, i64) {
            t.conn
                .query_row(
                    "SELECT s.total_ht, s.total_vat, s.total_ttc, i.vat_rate_percent, i.vat_amount, i.unit_price_ht
                     FROM sales s JOIN sale_items i ON i.sale_id = s.id",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                )
                .unwrap()
        };
        let before = snapshot(&t);

        let same = update(&mut t.conn, owner, rate, &input("Normal", 7.0), true).unwrap();
        assert_eq!(same, rate);

        // La pièce suit le nouveau taux…
        let part_rate: f64 = t
            .conn
            .query_row(
                "SELECT v.rate_percent FROM parts p JOIN vat_rates v ON v.id = p.vat_rate_id WHERE p.id = ?1",
                [part],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(part_rate, 7.0);
        // …mais la facture passée est intacte.
        assert_eq!(snapshot(&t), before);
        assert_eq!(before, (10000, 1900, 11900, 19.0, 1900, 10000));

        let details: String = t
            .conn
            .query_row("SELECT details FROM activity_log WHERE action = 'vat.updated'", [], |r| r.get(0))
            .unwrap();
        assert!(details.contains("ancien taux 19 %"));
        assert!(details.contains("nouveau taux 7 %"));
        assert!(details.contains("1 pièce(s) concernée(s)"));
    }

    #[test]
    fn rate_change_can_leave_existing_parts_on_the_old_rate() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let old = create(&mut t.conn, owner, &input("Normal", 19.0)).unwrap();
        let part = add_part(&t, "REF1", old);
        add_part(&t, "REF2", old);
        assert_eq!(find(&t, old).part_count, 2);

        let new = update(&mut t.conn, owner, old, &input("Normal 2027", 7.0), false).unwrap();
        assert_ne!(new, old);

        // L'ancien taux et ses pièces n'ont pas bougé.
        assert_eq!(find(&t, old).rate_percent, 19.0);
        assert_eq!(find(&t, old).name, "Normal");
        assert_eq!(find(&t, old).part_count, 2);
        let part_rate_id: i64 = t
            .conn
            .query_row("SELECT vat_rate_id FROM parts WHERE id = ?1", [part], |r| r.get(0))
            .unwrap();
        assert_eq!(part_rate_id, old);
        // Le nouveau taux prend le rôle de taux par défaut pour les nouvelles pièces.
        assert_eq!(find(&t, new).rate_percent, 7.0);
        assert!(find(&t, new).is_default);
        assert!(!find(&t, old).is_default);
    }

    #[test]
    fn unused_rate_or_simple_rename_is_updated_in_place() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let id = create(&mut t.conn, owner, &input("Normal", 19.0)).unwrap();
        // Aucune pièce : modification sur place même sans « appliquer aux pièces ».
        assert_eq!(update(&mut t.conn, owner, id, &input("Normal", 13.0), false).unwrap(), id);
        assert_eq!(find(&t, id).rate_percent, 13.0);

        add_part(&t, "REF1", id);
        // Simple changement de nom : sur place aussi.
        assert_eq!(update(&mut t.conn, owner, id, &input("Taux normal", 13.0), false).unwrap(), id);
        assert_eq!(find(&t, id).name, "Taux normal");
        assert_eq!(t.count("SELECT COUNT(*) FROM vat_rates"), 1);
    }

    #[test]
    fn default_rate_cannot_be_deactivated_and_inactive_rate_cannot_be_default() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let normal = create(&mut t.conn, owner, &input("Normal", 19.0)).unwrap();
        let reduced = create(&mut t.conn, owner, &input("Réduit", 7.0)).unwrap();

        assert!(set_active(&mut t.conn, owner, normal, false).is_err());
        set_active(&mut t.conn, owner, reduced, false).unwrap();
        assert!(!find(&t, reduced).active);
        assert!(set_default(&mut t.conn, owner, reduced).is_err());

        set_active(&mut t.conn, owner, reduced, true).unwrap();
        set_default(&mut t.conn, owner, reduced).unwrap();
        set_active(&mut t.conn, owner, normal, false).unwrap();
        assert!(!find(&t, normal).active);
    }

    #[test]
    fn rate_can_only_be_deleted_when_no_part_uses_it() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let normal = create(&mut t.conn, owner, &input("Normal", 19.0)).unwrap();
        let reduced = create(&mut t.conn, owner, &input("Réduit", 7.0)).unwrap();
        add_part(&t, "REF1", reduced);

        let refused = delete(&mut t.conn, owner, reduced).unwrap_err();
        assert!(refused.to_string().contains("1 pièce(s)"));
        // Le taux par défaut ne se supprime pas tant qu'il en existe un autre.
        assert!(delete(&mut t.conn, owner, normal).is_err());

        let unused = create(&mut t.conn, owner, &input("Inutile", 13.0)).unwrap();
        delete(&mut t.conn, owner, unused).unwrap();
        assert_eq!(t.count("SELECT COUNT(*) FROM vat_rates"), 2);
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'vat.deleted'"), 1);
    }

    #[test]
    fn last_remaining_rate_can_be_deleted_even_if_default() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let only = create(&mut t.conn, owner, &input("Normal", 19.0)).unwrap();
        delete(&mut t.conn, owner, only).unwrap();
        // Le prochain taux créé redevient le taux par défaut.
        let next = create(&mut t.conn, owner, &input("Réduit", 7.0)).unwrap();
        assert!(find(&t, next).is_default);
    }

    #[test]
    fn single_rate_applies_to_every_part() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        assert_eq!(single_rate(&t.conn, owner).unwrap(), None);
        set_single_rate(&mut t.conn, owner, 19.0).unwrap();
        assert_eq!(single_rate(&t.conn, owner).unwrap(), Some(19.0));

        let other = t.add_rate("Réduit", 7.0);
        let part = t.add_part("R1", "Plaquettes", other, 1, 0, 0);
        set_single_rate(&mut t.conn, owner, 13.0).unwrap();
        assert_eq!(single_rate(&t.conn, owner).unwrap(), Some(13.0));
        let percent: f64 = t
            .conn
            .query_row("SELECT v.rate_percent FROM parts p JOIN vat_rates v ON v.id = p.vat_rate_id WHERE p.id = ?1", [part], |r| r.get(0))
            .unwrap();
        assert_eq!(percent, 13.0);
        assert_eq!(t.count("SELECT COUNT(*) FROM vat_rates WHERE active = 1"), 1);
        assert!(set_single_rate(&mut t.conn, owner, 120.0).is_err());
    }
}
