//! Mise en page de la facture PDF (format A4).

use super::money::format_amount;
use super::pdf::{truncate, Font, Pdf, PAGE_HEIGHT};

pub struct InvoiceLine {
    pub reference: String,
    pub name: String,
    pub quantity: i64,
    pub unit_price_ht: i64,
    pub vat_rate_percent: f64,
    pub total_ht: i64,
}

pub struct InvoiceVatLine {
    pub rate_percent: f64,
    pub base_ht: i64,
    pub vat: i64,
}

pub struct InvoiceData {
    pub store_name: String,
    pub store_address: String,
    pub store_phone: String,
    pub invoice_number: String,
    /// Date déjà mise en forme (heure locale).
    pub date: String,
    pub buyer_label: Option<String>,
    pub seller: String,
    pub payment_method: String,
    pub discount_percent: f64,
    pub cancelled: bool,
    pub lines: Vec<InvoiceLine>,
    pub total_ht: i64,
    pub total_vat: i64,
    pub total_ttc: i64,
    /// Détail de la TVA par taux ; vide si le magasin n'est pas assujetti.
    pub vat_lines: Vec<InvoiceVatLine>,
    pub currency_symbol: String,
    pub currency_decimals: u32,
}

/// Affiche un pourcentage à la française : 19 %, 5,5 %.
pub fn format_percent(percent: f64) -> String {
    let text = format!("{percent:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{} %", text.replace('.', ","))
}

const LEFT: f32 = 40.0;
const RIGHT: f32 = 555.0;
const BOTTOM: f32 = PAGE_HEIGHT - 60.0;

// Bords droits des colonnes chiffrées.
const COL_QTY: f32 = 345.0;
const COL_UNIT: f32 = 425.0;
const COL_VAT: f32 = 475.0;
const COL_TOTAL: f32 = RIGHT;

fn table_header(pdf: &mut Pdf, y: f32, with_vat: bool) -> f32 {
    pdf.text(LEFT, y, 9.0, Font::Bold, "Référence");
    pdf.text(LEFT + 90.0, y, 9.0, Font::Bold, "Désignation");
    pdf.text_right(COL_QTY, y, 9.0, true, "Qté");
    pdf.text_right(COL_UNIT, y, 9.0, true, if with_vat { "P.U. HT" } else { "P.U." });
    if with_vat {
        pdf.text_right(COL_VAT, y, 9.0, true, "TVA");
    }
    pdf.text_right(COL_TOTAL, y, 9.0, true, if with_vat { "Total HT" } else { "Total" });
    pdf.line(LEFT, y + 5.0, RIGHT, y + 5.0, 0.8);
    y + 20.0
}

pub fn render(data: &InvoiceData) -> Vec<u8> {
    let money = |amount: i64| format_amount(amount, data.currency_decimals);
    let with_vat = !data.vat_lines.is_empty();
    let mut pdf = Pdf::new();

    // En-tête : magasin à gauche, facture à droite.
    pdf.text(LEFT, 60.0, 18.0, Font::Bold, &truncate(&data.store_name, 34));
    let mut y = 78.0;
    for line in data.store_address.lines().filter(|l| !l.trim().is_empty()).take(3) {
        pdf.text(LEFT, y, 10.0, Font::Regular, &truncate(line.trim(), 60));
        y += 13.0;
    }
    if !data.store_phone.trim().is_empty() {
        pdf.text(LEFT, y, 10.0, Font::Regular, &format!("Tél. : {}", data.store_phone.trim()));
    }

    pdf.text(400.0, 60.0, 18.0, Font::Bold, "FACTURE");
    pdf.text(400.0, 80.0, 10.0, Font::Regular, &format!("N° {}", data.invoice_number));
    pdf.text(400.0, 94.0, 10.0, Font::Regular, &format!("Date : {}", data.date));
    pdf.text(400.0, 108.0, 10.0, Font::Regular, &format!("Vendeur : {}", truncate(&data.seller, 20)));
    if data.cancelled {
        pdf.text(400.0, 128.0, 14.0, Font::Bold, "FACTURE ANNULÉE");
    }

    let mut y = 150.0;
    if let Some(buyer) = data.buyer_label.as_deref().map(str::trim).filter(|b| !b.is_empty()) {
        pdf.text(LEFT, y, 10.0, Font::Regular, &format!("Nom sur la facture : {}", truncate(buyer, 70)));
        y += 22.0;
    }

    y = table_header(&mut pdf, y, with_vat);
    for line in &data.lines {
        if y > BOTTOM {
            pdf.add_page();
            y = table_header(&mut pdf, 60.0, with_vat);
        }
        pdf.text(LEFT, y, 9.0, Font::Regular, &truncate(&line.reference, 16));
        pdf.text(LEFT + 90.0, y, 9.0, Font::Regular, &truncate(&line.name, 36));
        pdf.text_right(COL_QTY, y, 9.0, false, &line.quantity.to_string());
        pdf.text_right(COL_UNIT, y, 9.0, false, &money(line.unit_price_ht));
        if with_vat {
            pdf.text_right(COL_VAT, y, 9.0, false, &format_percent(line.vat_rate_percent));
        }
        pdf.text_right(COL_TOTAL, y, 9.0, false, &money(line.total_ht));
        y += 16.0;
    }
    pdf.line(LEFT, y - 6.0, RIGHT, y - 6.0, 0.8);

    // Totaux : gardés ensemble sur une même page.
    let needed = 60.0 + 16.0 * data.vat_lines.len() as f32;
    if y + needed > BOTTOM + 30.0 {
        pdf.add_page();
        y = 60.0;
    }
    y += 12.0;
    let label_x = 330.0;
    if data.discount_percent > 0.0 {
        pdf.text(label_x, y, 10.0, Font::Regular, "Remise appliquée");
        pdf.text_right(COL_TOTAL, y, 10.0, false, &format_percent(data.discount_percent));
        y += 16.0;
    }
    if with_vat {
        pdf.text(label_x, y, 10.0, Font::Regular, "Total HT");
        pdf.text_right(COL_TOTAL, y, 10.0, false, &money(data.total_ht));
        y += 16.0;
        for vat in &data.vat_lines {
            pdf.text(
                label_x,
                y,
                10.0,
                Font::Regular,
                &format!("TVA {} sur {}", format_percent(vat.rate_percent), money(vat.base_ht)),
            );
            pdf.text_right(COL_TOTAL, y, 10.0, false, &money(vat.vat));
            y += 16.0;
        }
        if data.vat_lines.len() > 1 {
            pdf.text(label_x, y, 10.0, Font::Regular, "Total TVA");
            pdf.text_right(COL_TOTAL, y, 10.0, false, &money(data.total_vat));
            y += 16.0;
        }
    }
    pdf.line(label_x, y - 8.0, RIGHT, y - 8.0, 0.8);
    y += 6.0;
    pdf.text(label_x, y, 12.0, Font::Bold, if with_vat { "Total TTC" } else { "Total" });
    pdf.text_right(
        COL_TOTAL,
        y,
        12.0,
        true,
        &format!("{} {}", money(data.total_ttc), data.currency_symbol),
    );
    y += 28.0;
    pdf.text(LEFT, y, 10.0, Font::Regular, &format!("Mode de paiement : {}", data.payment_method));
    if !with_vat {
        pdf.text(LEFT, y + 16.0, 9.0, Font::Regular, "TVA non applicable.");
    }

    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::pdf::contains;

    fn sample() -> InvoiceData {
        InvoiceData {
            store_name: "Moto Pièces Karoui".into(),
            store_address: "12 avenue de la République\nTunis".into(),
            store_phone: "71 000 000".into(),
            invoice_number: "FAC-000042".into(),
            date: "26/11/2026 10:30".into(),
            buyer_label: Some("Garage Ben Ali".into()),
            seller: "amine".into(),
            payment_method: "Espèces".into(),
            discount_percent: 5.0,
            cancelled: false,
            lines: vec![
                InvoiceLine { reference: "BG-CR7".into(), name: "Bougie CR7HSA".into(), quantity: 2, unit_price_ht: 10_000, vat_rate_percent: 19.0, total_ht: 19_000 },
                InvoiceLine { reference: "HU-1L".into(), name: "Huile 10W40".into(), quantity: 1, unit_price_ht: 20_000, vat_rate_percent: 7.0, total_ht: 19_000 },
            ],
            total_ht: 38_000,
            total_vat: 4_940,
            total_ttc: 42_940,
            vat_lines: vec![
                InvoiceVatLine { rate_percent: 7.0, base_ht: 19_000, vat: 1_330 },
                InvoiceVatLine { rate_percent: 19.0, base_ht: 19_000, vat: 3_610 },
            ],
            currency_symbol: "DT".into(),
            currency_decimals: 3,
        }
    }

    /// Validation de l'étape 6 : la facture porte le total HT, la TVA par taux et le TTC.
    #[test]
    fn invoice_shows_total_ht_vat_per_rate_and_ttc() {
        let bytes = render(&sample());
        assert!(bytes.starts_with(b"%PDF-1.4"));
        for expected in [
            "Moto Pièces Karoui",
            "N° FAC-000042",
            "Nom sur la facture : Garage Ben Ali",
            "Total HT",
            "(38,000)",
            "TVA 7 % sur 19,000",
            "(1,330)",
            "TVA 19 % sur 19,000",
            "(3,610)",
            "Total TVA",
            "(4,940)",
            "Total TTC",
            "(42,940 DT)",
            "Remise appliquée",
            "(5 %)",
            "Mode de paiement : Espèces",
        ] {
            assert!(contains(&bytes, expected), "texte absent de la facture : {expected}");
        }
        assert!(!contains(&bytes, "ANNULÉE"));
    }

    #[test]
    fn invoice_without_vat_has_no_vat_line() {
        let mut data = sample();
        data.vat_lines.clear();
        data.total_vat = 0;
        data.total_ttc = data.total_ht;
        data.cancelled = true;
        let bytes = render(&data);
        assert!(!contains(&bytes, "Total HT"));
        assert!(!contains(&bytes, "TVA 19"));
        assert!(contains(&bytes, "TVA non applicable."));
        assert!(contains(&bytes, "(38,000 DT)"));
        assert!(contains(&bytes, "FACTURE ANNULÉE"));
    }

    #[test]
    fn long_invoices_continue_on_following_pages() {
        let mut data = sample();
        data.lines = (0..120)
            .map(|i| InvoiceLine { reference: format!("R{i}"), name: format!("Pièce {i}"), quantity: 1, unit_price_ht: 1_000, vat_rate_percent: 19.0, total_ht: 1_000 })
            .collect();
        let bytes = render(&data);
        assert!(contains(&bytes, "/Count 3"));
        assert!(contains(&bytes, "(R119)"));
    }

    /// Écrit une facture d'exemple pour la regarder dans un lecteur PDF :
    /// `MOTOSTOCK_SAMPLE_PDF=chemin.pdf cargo test sample_invoice -- --ignored`
    #[test]
    #[ignore]
    fn sample_invoice_file() {
        if let Ok(path) = std::env::var("MOTOSTOCK_SAMPLE_PDF") {
            std::fs::write(path, render(&sample())).unwrap();
        }
    }

    #[test]
    fn percentages_are_formatted_in_french() {
        assert_eq!(format_percent(19.0), "19 %");
        assert_eq!(format_percent(5.5), "5,5 %");
        assert_eq!(format_percent(0.0), "0 %");
    }
}
