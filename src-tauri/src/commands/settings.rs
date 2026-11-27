//! Réglages généraux liés aux prix et à la TVA (section 14.1), stockés dans
//! la table `settings`. Ils sont lisibles par tout utilisateur connecté (ils
//! servent à l'affichage des prix) et modifiables avec la permission `settings.vat`.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::activity;
use crate::auth::{permissions, session};
use crate::error::{AppError, AppResult};
use crate::services::vat::PriceMode;
use crate::state::AppState;

const KEY_VAT_ENABLED: &str = "vat.enabled";
const KEY_PRICE_MODE: &str = "prices.mode";
const KEY_CURRENCY_SYMBOL: &str = "currency.symbol";
const KEY_CURRENCY_DECIMALS: &str = "currency.decimals";

const MAX_SYMBOL_LENGTH: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Faux pour un magasin non assujetti : plus aucune TVA sur les factures.
    pub vat_enabled: bool,
    /// Les prix saisis sont HT ou TTC.
    pub price_mode: PriceMode,
    pub currency_symbol: String,
    /// Nombre de décimales de la devise : 2 (centimes) ou 3 (millimes).
    pub currency_decimals: i64,
}

impl Default for Settings {
    /// Valeurs utilisées tant que le propriétaire n'a rien réglé.
    fn default() -> Self {
        Self {
            vat_enabled: true,
            price_mode: PriceMode::Ttc,
            currency_symbol: "DT".into(),
            currency_decimals: 3,
        }
    }
}

fn read(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

fn write(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

/// Lit les réglages, sans vérification de permission (usage interne).
pub fn load(conn: &Connection) -> AppResult<Settings> {
    let defaults = Settings::default();
    Ok(Settings {
        vat_enabled: read(conn, KEY_VAT_ENABLED)?.map_or(defaults.vat_enabled, |v| v == "1"),
        price_mode: read(conn, KEY_PRICE_MODE)?
            .and_then(|v| PriceMode::parse(&v))
            .unwrap_or(defaults.price_mode),
        currency_symbol: read(conn, KEY_CURRENCY_SYMBOL)?.unwrap_or(defaults.currency_symbol),
        currency_decimals: read(conn, KEY_CURRENCY_DECIMALS)?
            .and_then(|v| v.parse().ok())
            .unwrap_or(defaults.currency_decimals),
    })
}

pub fn get(conn: &Connection, session: Option<i64>) -> AppResult<Settings> {
    session::authenticate(conn, session)?;
    load(conn)
}

/// Vrai dès qu'un montant est enregistré dans la base.
fn amounts_exist(conn: &Connection) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM parts) OR EXISTS(SELECT 1 FROM sales) OR EXISTS(SELECT 1 FROM purchases)",
        [],
        |r| r.get(0),
    )?)
}

pub fn update(conn: &mut Connection, session: Option<i64>, new: &Settings) -> AppResult<Settings> {
    let actor = session::authorize(conn, session, permissions::SETTINGS_VAT)?;

    let symbol = new.currency_symbol.trim();
    if symbol.is_empty() || symbol.chars().count() > MAX_SYMBOL_LENGTH {
        return Err(AppError::Validation(format!(
            "Le symbole de la devise doit contenir entre 1 et {MAX_SYMBOL_LENGTH} caractères."
        )));
    }
    if ![2, 3].contains(&new.currency_decimals) {
        return Err(AppError::Validation(
            "Le nombre de décimales de la devise doit être 2 ou 3.".into(),
        ));
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let old = load(&tx)?;
    let new = Settings { currency_symbol: symbol.to_string(), ..new.clone() };

    // Les montants sont stockés dans la plus petite unité de la devise :
    // changer le nombre de décimales changerait la valeur de tous les montants.
    if old.currency_decimals != new.currency_decimals && amounts_exist(&tx)? {
        return Err(AppError::Validation(
            "Le nombre de décimales ne peut plus être modifié : des pièces, ventes ou achats \
             sont déjà enregistrés avec la précision actuelle."
                .into(),
        ));
    }

    let mut changes = Vec::new();
    if old.vat_enabled != new.vat_enabled {
        let label = |on: bool| if on { "activée" } else { "désactivée" };
        changes.push(format!("TVA {} → {}", label(old.vat_enabled), label(new.vat_enabled)));
    }
    if old.price_mode != new.price_mode {
        changes.push(format!(
            "prix saisis {} → {}",
            old.price_mode.as_str(),
            new.price_mode.as_str()
        ));
    }
    if old.currency_symbol != new.currency_symbol {
        changes.push(format!("devise « {} » → « {} »", old.currency_symbol, new.currency_symbol));
    }
    if old.currency_decimals != new.currency_decimals {
        changes.push(format!("décimales {} → {}", old.currency_decimals, new.currency_decimals));
    }

    write(&tx, KEY_VAT_ENABLED, if new.vat_enabled { "1" } else { "0" })?;
    write(&tx, KEY_PRICE_MODE, new.price_mode.as_str())?;
    write(&tx, KEY_CURRENCY_SYMBOL, &new.currency_symbol)?;
    write(&tx, KEY_CURRENCY_DECIMALS, &new.currency_decimals.to_string())?;
    if !changes.is_empty() {
        activity::record(
            &tx,
            Some(actor.id),
            "settings.updated",
            &format!("Réglages modifiés : {}", changes.join(" ; ")),
        )?;
    }
    tx.commit()?;
    Ok(new)
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppResult<Settings> {
    let conn = state.conn()?;
    get(&conn, state.session_user())
}

#[tauri::command]
pub fn update_settings(state: State<'_, AppState>, settings: Settings) -> AppResult<Settings> {
    let mut conn = state.conn()?;
    update(&mut conn, state.session_user(), &settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn defaults_apply_until_the_owner_changes_them() {
        let t = TestDb::new();
        assert_eq!(get(&t.conn, Some(t.owner)).unwrap(), Settings::default());
        assert_eq!(t.count("SELECT COUNT(*) FROM settings"), 0);
    }

    #[test]
    fn any_logged_in_user_can_read_but_only_settings_vat_can_write() {
        let mut t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        assert!(get(&t.conn, Some(vendeur)).is_ok());
        assert!(get(&t.conn, None).is_err());

        let wanted = Settings { vat_enabled: false, ..Settings::default() };
        assert!(matches!(
            update(&mut t.conn, Some(vendeur), &wanted),
            Err(AppError::Forbidden(_))
        ));
        assert!(get(&t.conn, Some(vendeur)).unwrap().vat_enabled);
    }

    #[test]
    fn owner_changes_settings_and_the_change_is_logged() {
        let mut t = TestDb::new();
        let wanted = Settings {
            vat_enabled: false,
            price_mode: PriceMode::Ht,
            currency_symbol: "  €  ".into(),
            currency_decimals: 2,
        };
        let saved = update(&mut t.conn, Some(t.owner), &wanted).unwrap();
        assert_eq!(saved.currency_symbol, "€");
        assert_eq!(load(&t.conn).unwrap(), saved);

        let details: String = t
            .conn
            .query_row("SELECT details FROM activity_log WHERE action = 'settings.updated'", [], |r| r.get(0))
            .unwrap();
        assert!(details.contains("TVA activée → désactivée"));
        assert!(details.contains("prix saisis TTC → HT"));
        assert!(details.contains("décimales 3 → 2"));

        // Enregistrer sans rien changer n'ajoute pas de ligne au journal.
        update(&mut t.conn, Some(t.owner), &saved).unwrap();
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'settings.updated'"), 1);
    }

    #[test]
    fn invalid_settings_are_rejected() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let bad_decimals = Settings { currency_decimals: 4, ..Settings::default() };
        assert!(update(&mut t.conn, owner, &bad_decimals).is_err());
        let no_symbol = Settings { currency_symbol: "  ".into(), ..Settings::default() };
        assert!(update(&mut t.conn, owner, &no_symbol).is_err());
    }

    #[test]
    fn decimals_are_frozen_once_amounts_exist() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        t.conn
            .execute_batch(
                "INSERT INTO vat_rates (name, rate_percent, is_default) VALUES ('Normal', 19, 1);
                 INSERT INTO parts (reference, name, sell_price, vat_rate_id) VALUES ('REF1', 'Bougie', 12500, 1);",
            )
            .unwrap();

        let two = Settings { currency_decimals: 2, ..Settings::default() };
        assert!(update(&mut t.conn, owner, &two).is_err());
        assert_eq!(load(&t.conn).unwrap().currency_decimals, 3);

        // Les autres réglages restent modifiables.
        let ht = Settings { price_mode: PriceMode::Ht, ..Settings::default() };
        assert!(update(&mut t.conn, owner, &ht).is_ok());
    }
}
