//! Petit générateur de PDF, sans dépendance : texte et traits sur des pages A4.
//!
//! Il n'utilise que les polices standard du format PDF (Helvetica et Courier),
//! qui n'ont pas besoin d'être embarquées dans le fichier. Les colonnes de
//! chiffres utilisent Courier, dont tous les caractères ont la même largeur :
//! l'alignement à droite est donc exact sans table de métriques.

use std::fmt::Write as _;

pub const PAGE_WIDTH: f32 = 595.0;
pub const PAGE_HEIGHT: f32 = 842.0;

/// Largeur d'un caractère Courier, en fraction de la taille de police.
const MONO_CHAR_WIDTH: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Regular,
    Bold,
    Mono,
    MonoBold,
}

impl Font {
    fn resource(self) -> &'static str {
        match self {
            Font::Regular => "F1",
            Font::Bold => "F2",
            Font::Mono => "F3",
            Font::MonoBold => "F4",
        }
    }
}

const BASE_FONTS: [&str; 4] = ["Helvetica", "Helvetica-Bold", "Courier", "Courier-Bold"];

#[derive(Default)]
pub struct Pdf {
    /// Instructions de dessin de chaque page.
    pages: Vec<Vec<u8>>,
}

impl Pdf {
    pub fn new() -> Self {
        Self { pages: vec![Vec::new()] }
    }

    pub fn add_page(&mut self) {
        self.pages.push(Vec::new());
    }

    #[cfg(test)]
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    fn current(&mut self) -> &mut Vec<u8> {
        self.pages.last_mut().expect("un PDF a toujours au moins une page")
    }

    /// Écrit un texte. `x` et `y` sont en points depuis le coin haut gauche de
    /// la page ; `y` désigne la ligne de base du texte.
    pub fn text(&mut self, x: f32, y: f32, size: f32, font: Font, text: &str) {
        let (encoded, _, _) = encoding_rs::WINDOWS_1252.encode(text);
        let mut literal = Vec::with_capacity(encoded.len() + 2);
        for &byte in encoded.iter() {
            match byte {
                b'(' | b')' | b'\\' => {
                    literal.push(b'\\');
                    literal.push(byte);
                }
                b'\r' | b'\n' => literal.push(b' '),
                _ => literal.push(byte),
            }
        }
        let page = self.current();
        let mut head = String::new();
        let _ = write!(head, "BT /{} {size:.2} Tf {x:.2} {:.2} Td (", font.resource(), PAGE_HEIGHT - y);
        page.extend_from_slice(head.as_bytes());
        page.extend_from_slice(&literal);
        page.extend_from_slice(b") Tj ET\n");
    }

    /// Écrit un texte en police à chasse fixe, aligné à droite sur `x_right`.
    pub fn text_right(&mut self, x_right: f32, y: f32, size: f32, bold: bool, text: &str) {
        let width = text.chars().count() as f32 * MONO_CHAR_WIDTH * size;
        let font = if bold { Font::MonoBold } else { Font::Mono };
        self.text(x_right - width, y, size, font, text);
    }

    /// Trace un trait.
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32) {
        let mut ops = String::new();
        let _ = writeln!(
            ops,
            "{width:.2} w {x1:.2} {:.2} m {x2:.2} {:.2} l S",
            PAGE_HEIGHT - y1,
            PAGE_HEIGHT - y2
        );
        self.current().extend_from_slice(ops.as_bytes());
    }

    /// Produit le fichier PDF.
    pub fn finish(self) -> Vec<u8> {
        // Objets : 1 catalogue, 2 liste des pages, 3 à 6 polices, puis pour
        // chaque page un objet page et un objet contenu.
        let page_count = self.pages.len();
        let page_object = |index: usize| 7 + 2 * index;

        let mut out: Vec<u8> = Vec::new();
        let mut offsets: Vec<usize> = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        let mut begin = |out: &mut Vec<u8>, number: usize| {
            offsets.push(out.len());
            out.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        };

        begin(&mut out, 1);
        out.extend_from_slice(b"<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

        begin(&mut out, 2);
        let kids: Vec<String> = (0..page_count).map(|i| format!("{} 0 R", page_object(i))).collect();
        out.extend_from_slice(
            format!("<< /Type /Pages /Kids [{}] /Count {page_count} >>\nendobj\n", kids.join(" ")).as_bytes(),
        );

        for (index, name) in BASE_FONTS.iter().enumerate() {
            begin(&mut out, 3 + index);
            out.extend_from_slice(
                format!(
                    "<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>\nendobj\n"
                )
                .as_bytes(),
            );
        }

        for (index, content) in self.pages.iter().enumerate() {
            begin(&mut out, page_object(index));
            out.extend_from_slice(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_WIDTH} {PAGE_HEIGHT}] \
                     /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R >> >> \
                     /Contents {} 0 R >>\nendobj\n",
                    page_object(index) + 1
                )
                .as_bytes(),
            );
            begin(&mut out, page_object(index) + 1);
            out.extend_from_slice(format!("<< /Length {} >>\nstream\n", content.len()).as_bytes());
            out.extend_from_slice(content);
            out.extend_from_slice(b"\nendstream\nendobj\n");
        }

        let xref_offset = out.len();
        let object_count = offsets.len() + 1;
        out.extend_from_slice(format!("xref\n0 {object_count}\n0000000000 65535 f \n").as_bytes());
        for offset in &offsets {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!("trailer\n<< /Size {object_count} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n").as_bytes(),
        );
        out
    }
}

/// Coupe un texte trop long pour une colonne, en ajoutant « … ».
pub fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
pub(crate) fn contains(bytes: &[u8], needle: &str) -> bool {
    let (encoded, _, _) = encoding_rs::WINDOWS_1252.encode(needle);
    bytes.windows(encoded.len()).any(|window| window == &encoded[..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn produces_a_well_formed_pdf() {
        let mut pdf = Pdf::new();
        pdf.text(40.0, 50.0, 12.0, Font::Bold, "Facture n° FAC-000001 (pièces détachées)");
        pdf.text_right(555.0, 70.0, 10.0, false, "1 250,500");
        pdf.line(40.0, 80.0, 555.0, 80.0, 0.5);
        pdf.add_page();
        pdf.text(40.0, 50.0, 12.0, Font::Regular, "Page 2");
        assert_eq!(pdf.page_count(), 2);
        let bytes = pdf.finish();

        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        assert!(contains(&bytes, "/Count 2"));
        // Les parenthèses sont échappées, les accents encodés en Windows-1252.
        assert!(contains(&bytes, "Facture n° FAC-000001 \\(pièces détachées\\)"));
        assert!(contains(&bytes, "1 250,500"));

        // La table des références pointe bien sur le début de chaque objet.
        let text = String::from_utf8_lossy(&bytes);
        let startxref: usize = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(bytes[startxref..].starts_with(b"xref\n"));
        // On relit la table à partir des octets : la position est en octets, pas en caractères.
        let table = String::from_utf8_lossy(&bytes[startxref..]);
        let entries: Vec<usize> = table
            .lines()
            .skip(3)
            .take_while(|l| l.ends_with(" n "))
            .map(|l| l[..10].parse().unwrap())
            .collect();
        assert_eq!(entries.len(), 6 + 2 * 2);
        for (index, offset) in entries.iter().enumerate() {
            assert!(bytes[*offset..].starts_with(format!("{} 0 obj", index + 1).as_bytes()), "objet {}", index + 1);
        }
    }

    #[test]
    fn right_aligned_text_ends_at_the_requested_position() {
        let mut pdf = Pdf::new();
        pdf.text_right(500.0, 100.0, 10.0, false, "12345");
        let bytes = pdf.finish();
        // 5 caractères × 0,6 × 10 pt = 30 pt → le texte commence à x = 470.
        assert!(contains(&bytes, "470.00 742.00 Td (12345)"));
    }

    #[test]
    fn long_text_is_truncated() {
        assert_eq!(truncate("Bougie", 10), "Bougie");
        assert_eq!(truncate("Plaquettes de frein avant", 10), "Plaquette…");
    }
}
