//! Conversion entre les montants saisis ou affichés (« 12,500 ») et leur forme
//! stockée : un entier dans la plus petite unité de la devise.

/// Convertit un texte en montant entier. Accepte la virgule ou le point comme
/// séparateur décimal et les espaces comme séparateurs de milliers.
/// Renvoie `None` si le texte n'est pas un montant positif valide ou s'il a
/// plus de décimales que la devise.
pub fn parse_amount(text: &str, decimals: u32) -> Option<i64> {
    let cleaned: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}')
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    // Le dernier séparateur rencontré est le séparateur décimal ; les autres
    // sont des séparateurs de milliers (« 1.250,50 » ou « 1,250.50 »).
    let (int_part, frac_part) = match cleaned.rfind([',', '.']) {
        Some(pos) => (&cleaned[..pos], &cleaned[pos + 1..]),
        None => (cleaned.as_str(), ""),
    };
    let int_digits: String = int_part.chars().filter(|c| *c != ',' && *c != '.').collect();
    if int_digits.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_digits.chars().all(|c| c.is_ascii_digit()) || !frac_part.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // Les zéros en trop à droite sont tolérés (« 12,5000 »), pas les autres chiffres.
    let frac_trimmed = frac_part.trim_end_matches('0');
    if frac_trimmed.len() > decimals as usize {
        return None;
    }
    let scale = 10_i64.checked_pow(decimals)?;
    let int_value: i64 = if int_digits.is_empty() { 0 } else { int_digits.parse().ok()? };
    let mut frac_value: i64 = if frac_trimmed.is_empty() { 0 } else { frac_trimmed.parse().ok()? };
    for _ in frac_trimmed.len()..decimals as usize {
        frac_value *= 10;
    }
    int_value.checked_mul(scale)?.checked_add(frac_value)
}

#[allow(dead_code)] // utilisé par les factures et les exports (étapes 6 et 8)
/// Affiche un montant entier à la française : `12500` avec 3 décimales → « 12,500 ».
pub fn format_amount(amount: i64, decimals: u32) -> String {
    let scale = 10_i64.pow(decimals);
    let sign = if amount < 0 { "-" } else { "" };
    let abs = amount.unsigned_abs();
    let int_part = abs / scale as u64;
    let frac_part = abs % scale as u64;

    // Séparateur de milliers : espace.
    let digits = int_part.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(c);
    }
    if decimals == 0 {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped},{frac_part:0width$}", width = decimals as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_notations() {
        assert_eq!(parse_amount("12,5", 3), Some(12_500));
        assert_eq!(parse_amount("12.500", 3), Some(12_500));
        assert_eq!(parse_amount("12", 2), Some(1_200));
        assert_eq!(parse_amount(" 1 250,50 ", 2), Some(125_050));
        assert_eq!(parse_amount("1.250,50", 2), Some(125_050));
        assert_eq!(parse_amount("1,250.50", 2), Some(125_050));
        assert_eq!(parse_amount("0,005", 3), Some(5));
        assert_eq!(parse_amount(",5", 2), Some(50));
        assert_eq!(parse_amount("12,50000", 2), Some(1_250));
    }

    #[test]
    fn rejects_invalid_amounts() {
        assert_eq!(parse_amount("", 2), None);
        assert_eq!(parse_amount("abc", 2), None);
        assert_eq!(parse_amount("-5", 2), None);
        assert_eq!(parse_amount("12,345", 2), None, "trop de décimales");
        assert_eq!(parse_amount(",", 2), None);
    }

    #[test]
    fn formats_amounts() {
        assert_eq!(format_amount(12_500, 3), "12,500");
        assert_eq!(format_amount(125_050, 2), "1 250,50");
        assert_eq!(format_amount(5, 3), "0,005");
        assert_eq!(format_amount(-1_234_567, 2), "-12 345,67");
        assert_eq!(format_amount(0, 2), "0,00");
    }
}
