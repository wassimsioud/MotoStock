//! Informations du magasin et numérotation des factures (section 4.8).
//! Lecture par tout utilisateur connecté (elles figurent sur les factures),
//! modification réservée à `settings.store`.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::activity;
use crate::auth::{permissions, session};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const KEY_NAME: &str = "store.name";
const KEY_ADDRESS: &str = "store.address";
const KEY_PHONE: &str = "store.phone";
const KEY_LOGO: &str = "store.logo";
const KEY_INVOICE_PREFIX: &str = "invoice.prefix";
const KEY_INVOICE_DIGITS: &str = "invoice.digits";
const KEY_INVOICE_NEXT: &str = "invoice.next";

/// Taille maximale du logo, une fois encodé pour être stocké.
const MAX_LOGO_LENGTH: usize = 400_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreInfo {
    pub name: String,
    pub address: String,
    pub phone: String,
    /// Image du logo au format « data:image/…;base64,… », ou vide.
    pub logo: String,
    /// Texte placé devant le numéro de facture, par exemple « FAC- ».
    pub invoice_prefix: String,
    /// Nombre de chiffres du numéro, complété par des zéros.
    pub invoice_digits: i64,
}

impl Default for StoreInfo {
    fn default() -> Self {
        Self {
            name: String::new(),
            address: String::new(),
            phone: String::new(),
            logo: String::new(),
            invoice_prefix: "FAC-".into(),
            invoice_digits: 6,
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

/// Lit les informations du magasin, sans vérification de permission (usage interne).
pub fn load(conn: &Connection) -> AppResult<StoreInfo> {
    let defaults = StoreInfo::default();
    Ok(StoreInfo {
        name: read(conn, KEY_NAME)?.unwrap_or(defaults.name),
        address: read(conn, KEY_ADDRESS)?.unwrap_or(defaults.address),
        phone: read(conn, KEY_PHONE)?.unwrap_or(defaults.phone),
        logo: read(conn, KEY_LOGO)?.unwrap_or(defaults.logo),
        invoice_prefix: read(conn, KEY_INVOICE_PREFIX)?.unwrap_or(defaults.invoice_prefix),
        invoice_digits: read(conn, KEY_INVOICE_DIGITS)?
            .and_then(|v| v.parse().ok())
            .unwrap_or(defaults.invoice_digits),
    })
}

/// Attribue le prochain numéro de facture. La numérotation est automatique et
/// continue : le compteur n'avance que si la transaction de la vente aboutit.
pub fn next_invoice_number(conn: &Connection) -> AppResult<String> {
    let info = load(conn)?;
    let mut number: i64 = read(conn, KEY_INVOICE_NEXT)?.and_then(|v| v.parse().ok()).unwrap_or(1);
    loop {
        let candidate = format!(
            "{}{number:0width$}",
            info.invoice_prefix,
            width = info.invoice_digits as usize
        );
        // Sécurité si le préfixe a été remis à une valeur déjà utilisée.
        let taken: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sales WHERE invoice_number = ?1)",
            [&candidate],
            |r| r.get(0),
        )?;
        number += 1;
        if !taken {
            write(conn, KEY_INVOICE_NEXT, &number.to_string())?;
            return Ok(candidate);
        }
    }
}

pub fn get(conn: &Connection, session: Option<i64>) -> AppResult<StoreInfo> {
    session::authenticate(conn, session)?;
    load(conn)
}

pub fn update(conn: &mut Connection, session: Option<i64>, new: &StoreInfo) -> AppResult<StoreInfo> {
    let actor = session::authorize(conn, session, permissions::SETTINGS_STORE)?;
    let new = StoreInfo {
        name: new.name.trim().to_string(),
        address: new.address.trim().to_string(),
        phone: new.phone.trim().to_string(),
        logo: new.logo.trim().to_string(),
        invoice_prefix: new.invoice_prefix.trim().to_string(),
        invoice_digits: new.invoice_digits,
    };
    if new.name.chars().count() > 100 || new.address.chars().count() > 300 || new.phone.chars().count() > 40 {
        return Err(AppError::Validation(
            "Nom (100), adresse (300) ou téléphone (40) trop long.".into(),
        ));
    }
    if new.invoice_prefix.chars().count() > 12 {
        return Err(AppError::Validation(
            "Le préfixe des factures doit contenir 12 caractères au plus.".into(),
        ));
    }
    if !(3..=10).contains(&new.invoice_digits) {
        return Err(AppError::Validation(
            "Le numéro de facture doit avoir entre 3 et 10 chiffres.".into(),
        ));
    }
    if !new.logo.is_empty() && !new.logo.starts_with("data:image/") {
        return Err(AppError::Validation("Le logo doit être une image.".into()));
    }
    if new.logo.len() > MAX_LOGO_LENGTH {
        return Err(AppError::Validation(
            "Le logo est trop lourd (300 Ko au plus). Choisissez une image plus petite.".into(),
        ));
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let old = load(&tx)?;
    write(&tx, KEY_NAME, &new.name)?;
    write(&tx, KEY_ADDRESS, &new.address)?;
    write(&tx, KEY_PHONE, &new.phone)?;
    write(&tx, KEY_LOGO, &new.logo)?;
    write(&tx, KEY_INVOICE_PREFIX, &new.invoice_prefix)?;
    write(&tx, KEY_INVOICE_DIGITS, &new.invoice_digits.to_string())?;
    if old != new {
        activity::record(
            &tx,
            Some(actor.id),
            "store.updated",
            &format!(
                "Informations du magasin modifiées (nom « {} », numérotation « {}{} »)",
                new.name,
                new.invoice_prefix,
                "0".repeat(new.invoice_digits as usize)
            ),
        )?;
    }
    tx.commit()?;
    Ok(new)
}

#[tauri::command]
pub fn get_store_info(state: State<'_, AppState>) -> AppResult<StoreInfo> {
    let conn = state.conn()?;
    get(&conn, state.session_user())
}

#[tauri::command]
pub fn update_store_info(state: State<'_, AppState>, info: StoreInfo) -> AppResult<StoreInfo> {
    let mut conn = state.conn()?;
    update(&mut conn, state.session_user(), &info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn store_info_is_readable_by_all_and_writable_with_settings_store() {
        let mut t = TestDb::new();
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));
        let wanted = StoreInfo { name: "  Moto Pièces  ".into(), phone: "71 000 000".into(), ..StoreInfo::default() };

        assert_eq!(get(&t.conn, vendeur).unwrap(), StoreInfo::default());
        assert!(get(&t.conn, None).is_err());
        assert!(matches!(update(&mut t.conn, vendeur, &wanted), Err(AppError::Forbidden(_))));

        let saved = update(&mut t.conn, Some(t.owner), &wanted).unwrap();
        assert_eq!(saved.name, "Moto Pièces");
        assert_eq!(get(&t.conn, vendeur).unwrap(), saved);
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'store.updated'"), 1);
    }

    #[test]
    fn invalid_store_info_is_rejected() {
        let mut t = TestDb::new();
        let owner = Some(t.owner);
        let base = StoreInfo::default();
        assert!(update(&mut t.conn, owner, &StoreInfo { invoice_digits: 2, ..base.clone() }).is_err());
        assert!(update(&mut t.conn, owner, &StoreInfo { invoice_prefix: "TROP-LONG-PREFIXE".into(), ..base.clone() }).is_err());
        assert!(update(&mut t.conn, owner, &StoreInfo { logo: "http://exemple/logo.png".into(), ..base.clone() }).is_err());
        assert!(update(&mut t.conn, owner, &StoreInfo { logo: format!("data:image/png;base64,{}", "A".repeat(500_000)), ..base.clone() }).is_err());
        assert!(update(&mut t.conn, owner, &StoreInfo { logo: "data:image/png;base64,AAAA".into(), ..base }).is_ok());
    }

    #[test]
    fn invoice_numbers_are_automatic_and_continuous() {
        let mut t = TestDb::new();
        assert_eq!(next_invoice_number(&t.conn).unwrap(), "FAC-000001");
        assert_eq!(next_invoice_number(&t.conn).unwrap(), "FAC-000002");

        update(&mut t.conn, Some(t.owner), &StoreInfo { invoice_prefix: "F2027/".into(), invoice_digits: 4, ..StoreInfo::default() }).unwrap();
        assert_eq!(next_invoice_number(&t.conn).unwrap(), "F2027/0003");

        // Dans une transaction abandonnée, le numéro n'est pas consommé.
        let tx = t.conn.transaction().unwrap();
        assert_eq!(next_invoice_number(&tx).unwrap(), "F2027/0004");
        drop(tx);
        assert_eq!(next_invoice_number(&t.conn).unwrap(), "F2027/0004");
    }
}
