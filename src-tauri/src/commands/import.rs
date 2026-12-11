//! Import initial du catalogue depuis un fichier CSV ou Excel (section 4.1).
//!
//! La première ligne du fichier contient les noms de colonnes. Colonnes
//! reconnues (accents, majuscules et espaces ignorés) : référence, désignation,
//! marque, catégorie, modèles compatibles, prix d'achat, prix de vente, TVA,
//! quantité, seuil minimum, emplacement, code-barres.
//!
//! Les références déjà présentes dans le catalogue sont ignorées ; les lignes
//! invalides sont signalées sans bloquer les autres. Tout l'import se fait
//! dans une seule transaction.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use calamine::Reader;
use rusqlite::{Connection, TransactionBehavior};
use serde::Serialize;
use tauri::State;

use super::parts::{self, PartInput};
use super::{activity, settings};
use crate::auth::{permissions, session};
use crate::error::{AppError, AppResult};
use crate::services::money::parse_amount;
use crate::services::vat::percent_to_hundredths;
use crate::state::AppState;

const MAX_REPORTED_ERRORS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Column {
    Reference,
    Name,
    Brand,
    Category,
    Models,
    PurchasePrice,
    SellPrice,
    Vat,
    Quantity,
    MinStock,
    Location,
    Barcode,
}

/// Minuscules, sans accents, lettres et chiffres seulement.
fn normalize_header(header: &str) -> String {
    header
        .trim_start_matches('\u{feff}')
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'à' | 'â' | 'ä' => Some('a'),
            'é' | 'è' | 'ê' | 'ë' => Some('e'),
            'î' | 'ï' => Some('i'),
            'ô' | 'ö' => Some('o'),
            'ù' | 'û' | 'ü' => Some('u'),
            'ç' => Some('c'),
            c if c.is_ascii_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

fn column_for(header: &str) -> Option<Column> {
    Some(match normalize_header(header).as_str() {
        "reference" | "ref" => Column::Reference,
        "designation" | "nom" | "name" | "libelle" => Column::Name,
        "marque" | "brand" => Column::Brand,
        "categorie" | "category" => Column::Category,
        "modelescompatibles" | "modeles" | "modele" | "compatiblemodels" | "compatibilite" => Column::Models,
        "prixachat" | "prixdachat" | "purchaseprice" | "achat" => Column::PurchasePrice,
        "prixvente" | "prixdevente" | "sellprice" | "vente" | "prix" => Column::SellPrice,
        "tva" | "tauxtva" | "tauxdetva" | "vat" | "vatrate" => Column::Vat,
        "quantite" | "quantiteenstock" | "stock" | "quantity" | "qte" => Column::Quantity,
        "seuil" | "seuilminimum" | "seuilmin" | "stockminimum" | "stockmin" | "minstock" => Column::MinStock,
        "emplacement" | "location" | "rayon" | "etagere" => Column::Location,
        "codebarres" | "codebarre" | "barcode" | "ean" => Column::Barcode,
        _ => return None,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportError {
    /// Numéro de ligne dans le fichier (la ligne de titres est la ligne 1).
    pub line: usize,
    pub message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    /// Vrai pour une simple vérification : rien n'a été enregistré.
    pub dry_run: bool,
    pub total_rows: usize,
    pub imported: usize,
    pub skipped_existing: usize,
    pub error_count: usize,
    /// Premières erreurs seulement.
    pub errors: Vec<ImportError>,
    /// Titres de colonnes non reconnus, donc ignorés.
    pub ignored_columns: Vec<String>,
}

/// Lit un fichier CSV : séparateur `;`, `,` ou tabulation détecté sur la ligne
/// de titres ; encodage UTF-8, sinon Windows-1252 (export Excel français).
fn read_csv(bytes: &[u8]) -> AppResult<Vec<Vec<String>>> {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    };
    let first_line = text.lines().next().unwrap_or("");
    let delimiter = [b';', b'\t', b',']
        .into_iter()
        .max_by_key(|d| first_line.bytes().filter(|b| b == d).count())
        .unwrap_or(b';');
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|e| AppError::Validation(format!("Fichier CSV illisible : {e}")))?;
        rows.push(record.iter().map(|cell| cell.trim().to_string()).collect());
    }
    Ok(rows)
}

/// Lit la première feuille d'un classeur Excel.
fn read_excel(path: &Path) -> AppResult<Vec<Vec<String>>> {
    let unreadable = |e: String| AppError::Validation(format!("Fichier Excel illisible : {e}"));
    let mut workbook = calamine::open_workbook_auto(path).map_err(|e| unreadable(e.to_string()))?;
    let range = workbook
        .worksheet_range_at(0)
        .ok_or_else(|| unreadable("le classeur ne contient aucune feuille".into()))?
        .map_err(|e| unreadable(e.to_string()))?;
    Ok(range
        .rows()
        .map(|row| row.iter().map(|cell| cell.to_string().trim().to_string()).collect())
        .collect())
}

fn read_table(path: &Path) -> AppResult<Vec<Vec<String>>> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match extension.as_str() {
        "xlsx" | "xlsm" | "xls" | "ods" => read_excel(path),
        _ => read_csv(&std::fs::read(path)?),
    }
}

fn parse_quantity(text: &str) -> Option<i64> {
    // Excel écrit parfois « 10.0 » pour un entier.
    let cleaned = text.replace([' ', '\u{a0}'], "").replace(',', ".");
    let value: f64 = cleaned.parse().ok()?;
    (value >= 0.0 && value.fract() == 0.0 && value < 1e12).then_some(value as i64)
}

/// Importe des lignes déjà lues. `rows[0]` est la ligne de titres.
pub fn import_rows(
    conn: &mut Connection,
    session: Option<i64>,
    rows: &[Vec<String>],
    dry_run: bool,
) -> AppResult<ImportReport> {
    let actor = session::authorize(conn, session, permissions::PARTS_EDIT)?;

    let Some(header) = rows.first() else {
        return Err(AppError::Validation("Le fichier est vide.".into()));
    };
    let mut columns: HashMap<Column, usize> = HashMap::new();
    let mut ignored_columns = Vec::new();
    for (index, title) in header.iter().enumerate() {
        match column_for(title) {
            Some(column) => {
                columns.entry(column).or_insert(index);
            }
            None if !title.trim().is_empty() => ignored_columns.push(title.trim().to_string()),
            None => {}
        }
    }
    if !columns.contains_key(&Column::Reference) || !columns.contains_key(&Column::Name) {
        return Err(AppError::Validation(
            "La première ligne du fichier doit contenir au moins les colonnes « référence » et « désignation »."
                .into(),
        ));
    }
    // Importer des prix demande les mêmes permissions que les saisir dans une fiche.
    if columns.contains_key(&Column::SellPrice) {
        actor.require(permissions::PRICES_SELL_EDIT)?;
    }
    if columns.contains_key(&Column::PurchasePrice) {
        actor.require(permissions::PRICES_PURCHASE_VIEW)?;
    }

    let decimals = settings::load(conn)?.currency_decimals as u32;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

    // Taux de TVA actifs, retrouvés par leur pourcentage.
    let mut rates: HashMap<i64, i64> = HashMap::new();
    let mut default_rate = None;
    {
        let mut stmt = tx.prepare(
            "SELECT id, rate_percent, is_default FROM vat_rates WHERE active = 1 ORDER BY is_default, id DESC",
        )?;
        let mut found = stmt.query([])?;
        while let Some(row) = found.next()? {
            let (id, percent, is_default): (i64, f64, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
            rates.insert(percent_to_hundredths(percent), id);
            if is_default != 0 {
                default_rate = Some(id);
            }
        }
    }
    let mut known: HashSet<String> = {
        let mut stmt = tx.prepare("SELECT reference FROM parts")?;
        let references = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<_, _>>()?;
        references
    };
    let existing_before = known.clone();

    let mut report = ImportReport {
        dry_run,
        total_rows: 0,
        imported: 0,
        skipped_existing: 0,
        error_count: 0,
        errors: Vec::new(),
        ignored_columns,
    };

    for (index, row) in rows.iter().enumerate().skip(1) {
        let cell = |column: Column| -> &str {
            columns.get(&column).and_then(|i| row.get(*i)).map_or("", |c| c.trim())
        };
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        report.total_rows += 1;

        let outcome: Result<Option<(PartInput, i64)>, String> = (|| {
            let reference = cell(Column::Reference);
            let name = cell(Column::Name);
            if reference.is_empty() {
                return Err("référence manquante".to_string());
            }
            if name.is_empty() {
                return Err("désignation manquante".to_string());
            }
            if existing_before.contains(reference) {
                return Ok(None);
            }
            if known.contains(reference) {
                return Err(format!("référence « {reference} » en double dans le fichier"));
            }
            let amount = |column: Column, label: &str| -> Result<Option<i64>, String> {
                match cell(column) {
                    "" => Ok(None),
                    text => parse_amount(text, decimals)
                        .map(Some)
                        .ok_or_else(|| format!("{label} invalide : « {text} »")),
                }
            };
            let whole = |column: Column, label: &str| -> Result<i64, String> {
                match cell(column) {
                    "" => Ok(0),
                    text => parse_quantity(text).ok_or_else(|| format!("{label} invalide : « {text} »")),
                }
            };
            let vat_rate_id = match cell(Column::Vat).trim_end_matches('%').trim() {
                "" => default_rate.ok_or("aucun taux de TVA par défaut n'est défini")?,
                text => {
                    let percent: f64 = text
                        .replace(',', ".")
                        .parse()
                        .map_err(|_| format!("taux de TVA invalide : « {text} »"))?;
                    *rates
                        .get(&percent_to_hundredths(percent))
                        .ok_or_else(|| format!("aucun taux de TVA actif de {text} % n'existe"))?
                }
            };
            let optional = |column: Column| Some(cell(column).to_string()).filter(|c| !c.is_empty());
            let input = PartInput {
                reference: reference.to_string(),
                name: name.to_string(),
                brand: optional(Column::Brand),
                category: optional(Column::Category),
                moto_brand: None,
                supplier: None,
                compatible_models: optional(Column::Models),
                purchase_price: amount(Column::PurchasePrice, "prix d'achat")?,
                sell_price: amount(Column::SellPrice, "prix de vente")?,
                vat_rate_id: Some(vat_rate_id),
                quantity: Some(whole(Column::Quantity, "quantité")?),
                min_stock: whole(Column::MinStock, "seuil minimum")?,
                location: optional(Column::Location),
                barcode: optional(Column::Barcode),
            };
            if reference.chars().count() > 60 || name.chars().count() > 200 {
                return Err("référence ou désignation trop longue".to_string());
            }
            Ok(Some((input, vat_rate_id)))
        })();

        match outcome {
            Ok(None) => report.skipped_existing += 1,
            Ok(Some((input, vat_rate_id))) => {
                parts::insert_part(&tx, actor.id, &input, vat_rate_id, "Stock initial (import)")?;
                known.insert(input.reference);
                report.imported += 1;
            }
            Err(message) => {
                report.error_count += 1;
                if report.errors.len() < MAX_REPORTED_ERRORS {
                    report.errors.push(ImportError { line: index + 1, message });
                }
            }
        }
    }

    if dry_run {
        // Simple vérification : la transaction est abandonnée, rien n'est enregistré.
        return Ok(report);
    }
    if report.imported > 0 {
        activity::record(
            &tx,
            Some(actor.id),
            "parts.imported",
            &format!(
                "Import du catalogue : {} pièce(s) ajoutée(s), {} déjà présente(s), {} ligne(s) en erreur",
                report.imported, report.skipped_existing, report.error_count
            ),
        )?;
    }
    tx.commit()?;
    Ok(report)
}

pub fn import_file(
    conn: &mut Connection,
    session: Option<i64>,
    path: &Path,
    dry_run: bool,
) -> AppResult<ImportReport> {
    // La permission est vérifiée avant même de lire le fichier.
    session::authorize(conn, session, permissions::PARTS_EDIT)?;
    let rows = read_table(path)?;
    import_rows(conn, session, &rows, dry_run)
}

#[tauri::command]
pub fn import_parts(state: State<'_, AppState>, path: String, dry_run: bool) -> AppResult<ImportReport> {
    let mut conn = state.conn()?;
    import_file(&mut conn, state.session_user(), Path::new(&path), dry_run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    fn rows(lines: &[&str]) -> Vec<Vec<String>> {
        lines.iter().map(|l| l.split(';').map(|c| c.to_string()).collect()).collect()
    }

    const HEADER: &str = "Référence;Désignation;Marque;Catégorie;Modèles compatibles;Prix d'achat;Prix de vente;TVA;Quantité;Seuil minimum;Emplacement;Code-barres";

    #[test]
    fn valid_file_is_imported_with_stock_movements() {
        let mut t = TestDb::new();
        t.add_rate("Normal", 19.0);
        t.add_rate("Réduit", 7.0);
        let data = rows(&[
            HEADER,
            "BG-CR7;Bougie CR7HSA;NGK;Allumage;Yamaha YBR 125;6,000;12,500;19;10;3;A-12;6130001",
            "PL-AV01;Plaquettes avant;Brembo;Freinage;Honda CBR 600;45;89,9;7%;4;2;B-01;",
            ";;;;;;;;;;;",
            "FH-100;Filtre à huile;;;;;;;;;;",
        ]);
        let report = import_rows(&mut t.conn, Some(t.owner), &data, false).unwrap();
        assert_eq!((report.total_rows, report.imported, report.error_count), (3, 3, 0));

        let (sell, purchase, quantity, min_stock, rate): (i64, i64, i64, i64, f64) = t
            .conn
            .query_row(
                "SELECT p.sell_price, p.purchase_price, p.quantity, p.min_stock, v.rate_percent
                 FROM parts p JOIN vat_rates v ON v.id = p.vat_rate_id WHERE p.reference = 'PL-AV01'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!((sell, purchase, quantity, min_stock, rate), (89_900, 45_000, 4, 2, 7.0));

        // Colonnes vides : taux par défaut, prix et stock à zéro.
        let (sell, rate): (i64, f64) = t
            .conn
            .query_row(
                "SELECT p.sell_price, v.rate_percent FROM parts p JOIN vat_rates v ON v.id = p.vat_rate_id
                 WHERE p.reference = 'FH-100'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((sell, rate), (0, 19.0));

        assert_eq!(t.count("SELECT COUNT(*) FROM brands"), 2);
        assert_eq!(t.count("SELECT COUNT(*) FROM stock_movements WHERE reason = 'Stock initial (import)'"), 2);
        assert_eq!(t.count("SELECT SUM(quantity) FROM stock_movements"), 14);
        assert_eq!(t.count("SELECT COUNT(*) FROM activity_log WHERE action = 'parts.imported'"), 1);
    }

    #[test]
    fn bad_lines_are_reported_and_good_lines_are_kept() {
        let mut t = TestDb::new();
        let rate = t.add_rate("Normal", 19.0);
        t.add_part("DEJA-LA", "Déjà au catalogue", rate, 1, 0, 0);
        let data = rows(&[
            "ref;nom;prix;tva;stock;colonne inconnue",
            "OK-1;Bonne ligne;10;19;5;x",
            ";Sans référence;10;19;5;x",
            "SANS-NOM;;10;19;5;x",
            "PRIX;Prix invalide;dix;19;5;x",
            "TVA;Taux inexistant;10;13;5;x",
            "QTE;Quantité invalide;10;19;2,5;x",
            "DEJA-LA;Déjà au catalogue;10;19;5;x",
            "OK-1;Doublon dans le fichier;10;19;5;x",
            "OK-2;Autre bonne ligne;12,345;;;x",
        ]);
        let report = import_rows(&mut t.conn, Some(t.owner), &data, false).unwrap();

        assert_eq!(report.total_rows, 9);
        assert_eq!(report.imported, 2);
        assert_eq!(report.skipped_existing, 1);
        assert_eq!(report.error_count, 6);
        assert_eq!(report.ignored_columns, vec!["colonne inconnue"]);
        let lines: Vec<usize> = report.errors.iter().map(|e| e.line).collect();
        assert_eq!(lines, vec![3, 4, 5, 6, 7, 9]);
        assert!(report.errors[3].message.contains("13 %"));
        assert_eq!(t.count("SELECT COUNT(*) FROM parts"), 3);
        assert_eq!(t.count("SELECT sell_price FROM parts WHERE reference = 'OK-2'"), 12_345);
    }

    #[test]
    fn dry_run_checks_the_file_without_saving_anything() {
        let mut t = TestDb::new();
        t.add_rate("Normal", 19.0);
        let data = rows(&[HEADER, "A;Pièce A;NGK;Moteur;;1;2;19;3;1;;", "B;;;;;;;;;;;"]);
        let report = import_rows(&mut t.conn, Some(t.owner), &data, true).unwrap();
        assert!(report.dry_run);
        assert_eq!((report.imported, report.error_count), (1, 1));
        assert_eq!(t.count("SELECT COUNT(*) FROM parts"), 0);
        assert_eq!(t.count("SELECT COUNT(*) FROM brands"), 0);
        assert_eq!(t.count("SELECT COUNT(*) FROM stock_movements"), 0);
    }

    #[test]
    fn import_respects_permissions() {
        let mut t = TestDb::new();
        t.add_rate("Normal", 19.0);
        let vendeur = Some(t.add_user("vendeur1", "Vendeur"));
        let magasinier = Some(t.add_user("magasinier1", "Magasinier"));
        let with_prices = rows(&[HEADER, "A;Pièce A;;;;1;2;19;3;1;;"]);
        let without_prices = rows(&["référence;désignation;quantité", "A;Pièce A;3"]);

        assert!(matches!(import_rows(&mut t.conn, vendeur, &without_prices, false), Err(AppError::Forbidden(_))));
        // Le Magasinier n'a pas le droit de fixer des prix : fichier avec prix refusé.
        assert!(matches!(import_rows(&mut t.conn, magasinier, &with_prices, false), Err(AppError::Forbidden(_))));
        assert_eq!(t.count("SELECT COUNT(*) FROM parts"), 0);
        assert_eq!(import_rows(&mut t.conn, magasinier, &without_prices, false).unwrap().imported, 1);
    }

    #[test]
    fn file_without_required_columns_is_refused() {
        let mut t = TestDb::new();
        t.add_rate("Normal", 19.0);
        assert!(import_rows(&mut t.conn, Some(t.owner), &rows(&["marque;prix", "NGK;10"]), false).is_err());
        assert!(import_rows(&mut t.conn, Some(t.owner), &[], false).is_err());
    }

    #[test]
    fn csv_files_are_read_with_any_usual_separator_and_encoding() {
        let utf8 = "\u{feff}Référence;Désignation\r\nA-1;Câble d'embrayage\r\n";
        let table = read_csv(utf8.as_bytes()).unwrap();
        assert_eq!(column_for(&table[0][0]), Some(Column::Reference));
        assert_eq!(table[1], vec!["A-1", "Câble d'embrayage"]);

        // Export Excel français : Windows-1252.
        let (latin, _, _) = encoding_rs::WINDOWS_1252.encode("Référence;Désignation\nA-1;Câble\n");
        let table = read_csv(&latin).unwrap();
        assert_eq!(table[0][1], "Désignation");
        assert_eq!(table[1][1], "Câble");

        let comma = read_csv(b"reference,designation,prix\nA-1,\"Kit chaine, complet\",\"12,5\"\n").unwrap();
        assert_eq!(comma[1], vec!["A-1", "Kit chaine, complet", "12,5"]);
        let tab = read_csv(b"reference\tdesignation\nA-1\tDisque\n").unwrap();
        assert_eq!(tab[1], vec!["A-1", "Disque"]);
    }

    #[test]
    fn csv_file_on_disk_is_imported() {
        let mut t = TestDb::new();
        t.add_rate("Normal", 19.0);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalogue.csv");
        std::fs::write(&path, "référence;désignation;prix de vente\nA-1;Disque de frein;120\n").unwrap();
        let report = import_file(&mut t.conn, Some(t.owner), &path, false).unwrap();
        assert_eq!(report.imported, 1);
        assert_eq!(t.count("SELECT sell_price FROM parts"), 120_000);
        assert!(import_file(&mut t.conn, Some(t.owner), &dir.path().join("absent.csv"), false).is_err());
    }
}
