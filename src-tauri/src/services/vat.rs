//! Calcul HT / TVA / TTC (section 14.2).
//!
//! Tous les montants sont des entiers exprimés dans la plus petite unité de la
//! devise (centimes ou millimes) : arrondir à l'entier, c'est arrondir à la
//! précision de la devise. Les pourcentages ont deux décimales et sont
//! manipulés en centièmes de pour cent pour éviter toute erreur de virgule
//! flottante.
//!
//! Règles appliquées :
//!  * la remise s'applique avant le calcul de la TVA ;
//!  * prix saisi HT  : TVA = HT × taux / 100 ; TTC = HT + TVA ;
//!  * prix saisi TTC : HT = TTC / (1 + taux / 100) ; TVA = TTC − HT ;
//!  * l'arrondi est fait sur chaque ligne, puis les lignes sont additionnées ;
//!  * TVA désactivée (magasin non assujetti) : aucune TVA, HT = TTC.

#![allow(dead_code)] // le calcul des ventes est branché à l'étape 6

use serde::{Deserialize, Serialize};

/// Sens des prix saisis dans le logiciel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PriceMode {
    #[serde(rename = "HT")]
    Ht,
    #[serde(rename = "TTC")]
    Ttc,
}

impl PriceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PriceMode::Ht => "HT",
            PriceMode::Ttc => "TTC",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "HT" => Some(PriceMode::Ht),
            "TTC" => Some(PriceMode::Ttc),
            _ => None,
        }
    }
}

/// Convertit un pourcentage (19.5) en centièmes de pour cent (1950).
pub fn percent_to_hundredths(percent: f64) -> i64 {
    (percent * 100.0).round() as i64
}

/// Arrondit un pourcentage à deux décimales.
pub fn round_percent(percent: f64) -> f64 {
    percent_to_hundredths(percent) as f64 / 100.0
}

/// Division entière arrondie au plus proche (0,5 arrondi vers le haut), pour des valeurs positives.
fn div_round(numerator: i128, denominator: i128) -> i64 {
    ((2 * numerator + denominator) / (2 * denominator)) as i64
}

#[derive(Debug, Clone, Copy)]
pub struct LineInput {
    /// Prix unitaire tel que saisi (HT ou TTC selon le réglage).
    pub unit_price: i64,
    pub quantity: i64,
    pub vat_rate_percent: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineTotals {
    pub ht: i64,
    pub vat: i64,
    pub ttc: i64,
    /// Taux réellement appliqué (0 si la TVA est désactivée).
    pub vat_rate_percent: f64,
}

/// Une ligne du détail de TVA d'une facture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VatSummary {
    pub rate_percent: f64,
    pub base_ht: i64,
    pub vat: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Totals {
    pub lines: Vec<LineTotals>,
    pub total_ht: i64,
    pub total_vat: i64,
    pub total_ttc: i64,
    /// Détail par taux, du plus petit au plus grand. Vide si la TVA est désactivée.
    pub vat_by_rate: Vec<VatSummary>,
}

/// Décompose un montant saisi en (HT, TVA, TTC).
pub fn split_amount(amount: i64, rate_percent: f64, mode: PriceMode, vat_enabled: bool) -> (i64, i64, i64) {
    let rate = if vat_enabled { percent_to_hundredths(rate_percent) } else { 0 };
    match mode {
        PriceMode::Ht => {
            let vat = div_round(amount as i128 * rate as i128, 10_000);
            (amount, vat, amount + vat)
        }
        PriceMode::Ttc => {
            let ht = div_round(amount as i128 * 10_000, 10_000 + rate as i128);
            (ht, amount - ht, amount)
        }
    }
}

/// Calcule une ligne : quantité, remise, puis TVA.
pub fn compute_line(
    line: &LineInput,
    discount_percent: f64,
    mode: PriceMode,
    vat_enabled: bool,
) -> LineTotals {
    let gross = line.unit_price as i128 * line.quantity as i128;
    let discount = div_round(gross * percent_to_hundredths(discount_percent) as i128, 10_000);
    let discounted = gross as i64 - discount;
    let (ht, vat, ttc) = split_amount(discounted, line.vat_rate_percent, mode, vat_enabled);
    LineTotals {
        ht,
        vat,
        ttc,
        vat_rate_percent: if vat_enabled { round_percent(line.vat_rate_percent) } else { 0.0 },
    }
}

/// Calcule toutes les lignes d'une vente et ses totaux.
pub fn compute_totals(
    lines: &[LineInput],
    discount_percent: f64,
    mode: PriceMode,
    vat_enabled: bool,
) -> Totals {
    let computed: Vec<LineTotals> = lines
        .iter()
        .map(|line| compute_line(line, discount_percent, mode, vat_enabled))
        .collect();

    let mut by_rate: std::collections::BTreeMap<i64, (i64, i64)> = Default::default();
    if vat_enabled {
        for line in &computed {
            let entry = by_rate.entry(percent_to_hundredths(line.vat_rate_percent)).or_default();
            entry.0 += line.ht;
            entry.1 += line.vat;
        }
    }

    Totals {
        total_ht: computed.iter().map(|l| l.ht).sum(),
        total_vat: computed.iter().map(|l| l.vat).sum(),
        total_ttc: computed.iter().map(|l| l.ttc).sum(),
        vat_by_rate: by_rate
            .into_iter()
            .map(|(rate, (base_ht, vat))| VatSummary { rate_percent: rate as f64 / 100.0, base_ht, vat })
            .collect(),
        lines: computed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(unit_price: i64, quantity: i64, rate: f64) -> LineInput {
        LineInput { unit_price, quantity, vat_rate_percent: rate }
    }

    #[test]
    fn price_entered_excluding_tax() {
        // 100,00 HT à 19 % → TVA 19,00 ; TTC 119,00
        let l = compute_line(&line(10_000, 1, 19.0), 0.0, PriceMode::Ht, true);
        assert_eq!((l.ht, l.vat, l.ttc), (10_000, 1_900, 11_900));
    }

    #[test]
    fn price_entered_including_tax() {
        // 119,00 TTC à 19 % → HT 100,00 ; TVA 19,00
        let l = compute_line(&line(11_900, 1, 19.0), 0.0, PriceMode::Ttc, true);
        assert_eq!((l.ht, l.vat, l.ttc), (10_000, 1_900, 11_900));

        // 100,00 TTC à 19 % → HT 84,03 (84,0336…) ; TVA 15,97
        let l = compute_line(&line(10_000, 1, 19.0), 0.0, PriceMode::Ttc, true);
        assert_eq!((l.ht, l.vat, l.ttc), (8_403, 1_597, 10_000));
    }

    #[test]
    fn ht_plus_vat_always_equals_ttc() {
        for mode in [PriceMode::Ht, PriceMode::Ttc] {
            for price in [1, 7, 333, 9_999, 123_457] {
                for rate in [0.0, 5.5, 7.0, 13.0, 19.0, 20.0] {
                    for discount in [0.0, 2.5, 5.0, 33.33] {
                        let l = compute_line(&line(price, 3, rate), discount, mode, true);
                        assert_eq!(l.ht + l.vat, l.ttc, "{mode:?} {price} {rate} {discount}");
                    }
                }
            }
        }
    }

    #[test]
    fn discount_is_applied_before_vat() {
        // 2 × 100,00 HT, remise 10 % → HT 180,00 ; TVA 19 % = 34,20 ; TTC 214,20
        let l = compute_line(&line(10_000, 2, 19.0), 10.0, PriceMode::Ht, true);
        assert_eq!((l.ht, l.vat, l.ttc), (18_000, 3_420, 21_420));

        // En TTC : 2 × 119,00, remise 10 % → TTC 214,20 ; HT 180,00 ; TVA 34,20
        let l = compute_line(&line(11_900, 2, 19.0), 10.0, PriceMode::Ttc, true);
        assert_eq!((l.ht, l.vat, l.ttc), (18_000, 3_420, 21_420));

        let free = compute_line(&line(10_000, 2, 19.0), 100.0, PriceMode::Ht, true);
        assert_eq!((free.ht, free.vat, free.ttc), (0, 0, 0));
    }

    #[test]
    fn sale_mixing_two_rates_gives_two_exact_vat_lines() {
        let totals = compute_totals(
            &[line(10_000, 1, 19.0), line(5_000, 2, 7.0), line(2_000, 1, 19.0)],
            0.0,
            PriceMode::Ht,
            true,
        );
        assert_eq!(
            totals.vat_by_rate,
            vec![
                VatSummary { rate_percent: 7.0, base_ht: 10_000, vat: 700 },
                VatSummary { rate_percent: 19.0, base_ht: 12_000, vat: 2_280 },
            ]
        );
        assert_eq!(totals.total_ht, 22_000);
        assert_eq!(totals.total_vat, 2_980);
        assert_eq!(totals.total_ttc, 24_980);
    }

    #[test]
    fn rounding_is_done_per_line_then_summed() {
        // 3 lignes de 0,33 HT à 19 % : 0,0627 → 0,06 par ligne, soit 0,18 au total
        // (et non 0,99 × 19 % = 0,1881 → 0,19).
        let totals = compute_totals(&[line(33, 1, 19.0); 3], 0.0, PriceMode::Ht, true);
        assert_eq!(totals.total_vat, 18);
        assert_eq!(totals.total_ht, 99);
        assert_eq!(totals.total_ttc, 117);
        assert_eq!(totals.vat_by_rate, vec![VatSummary { rate_percent: 19.0, base_ht: 99, vat: 18 }]);
    }

    #[test]
    fn half_units_round_up() {
        // 0,50 à 19 % = 0,095 → 0,10
        assert_eq!(compute_line(&line(50, 1, 19.0), 0.0, PriceMode::Ht, true).vat, 10);
        // Remise de 5 % sur 0,10 = 0,005 → 0,01
        assert_eq!(compute_line(&line(10, 1, 0.0), 5.0, PriceMode::Ht, true).ht, 9);
    }

    #[test]
    fn works_with_three_decimal_currencies() {
        // 12,345 dinars (12 345 millimes) HT à 7 % → TVA 0,864 (864,15) ; TTC 13,209
        let l = compute_line(&line(12_345, 1, 7.0), 0.0, PriceMode::Ht, true);
        assert_eq!((l.ht, l.vat, l.ttc), (12_345, 864, 13_209));
    }

    #[test]
    fn zero_rate_handles_exempt_parts() {
        let totals = compute_totals(&[line(10_000, 1, 0.0), line(10_000, 1, 19.0)], 0.0, PriceMode::Ttc, true);
        assert_eq!(totals.lines[0], LineTotals { ht: 10_000, vat: 0, ttc: 10_000, vat_rate_percent: 0.0 });
        assert_eq!(totals.vat_by_rate.len(), 2);
        assert_eq!(totals.vat_by_rate[0], VatSummary { rate_percent: 0.0, base_ht: 10_000, vat: 0 });
    }

    #[test]
    fn vat_can_be_disabled_completely() {
        for mode in [PriceMode::Ht, PriceMode::Ttc] {
            let totals = compute_totals(&[line(10_000, 2, 19.0)], 10.0, mode, false);
            assert_eq!(totals.total_ht, 18_000);
            assert_eq!(totals.total_vat, 0);
            assert_eq!(totals.total_ttc, 18_000);
            assert!(totals.vat_by_rate.is_empty(), "aucune ligne TVA sur la facture");
            assert_eq!(totals.lines[0].vat_rate_percent, 0.0);
        }
    }

    #[test]
    fn percentages_keep_two_decimals() {
        assert_eq!(percent_to_hundredths(19.0), 1_900);
        assert_eq!(percent_to_hundredths(5.5), 550);
        assert_eq!(round_percent(7.006), 7.01);
        assert_eq!(round_percent(19.999), 20.0);
        assert_eq!(PriceMode::parse("TTC"), Some(PriceMode::Ttc));
        assert_eq!(PriceMode::parse("ttc"), None);
        assert_eq!(PriceMode::Ht.as_str(), "HT");
    }
}
