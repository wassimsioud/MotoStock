//! Export d'un tableau (rapport, liste) en CSV, Excel ou PDF (section 4.6).

use std::path::Path;

use rust_xlsxwriter::{Format, Workbook};
use serde::Deserialize;

use super::money::format_amount;
use super::pdf::{truncate, Font, Pdf, PAGE_HEIGHT};
use crate::error::{AppError, AppResult};

/// Une cellule envoyée par l'interface.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Cell {
    /// Montant en plus petite unité de la devise : `{ "money": 12500 }`.
    Money { money: i64 },
    Number(f64),
    Text(String),
    Empty,
}

pub struct Table<'a> {
    pub title: &'a str,
    /// Ligne sous le titre : période, filtres, date d'édition.
    pub subtitle: &'a str,
    pub headers: &'a [String],
    pub rows: &'a [Vec<Cell>],
    pub currency_decimals: u32,
}

fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value:.2}").replace('.', ",")
    }
}

impl Table<'_> {
    fn cell_text(&self, cell: &Cell) -> String {
        match cell {
            Cell::Money { money } => format_amount(*money, self.currency_decimals),
            Cell::Number(value) => format_number(*value),
            Cell::Text(text) => text.clone(),
            Cell::Empty => String::new(),
        }
    }

    /// CSV lisible par Excel en français : point-virgule, virgule décimale, UTF-8 avec BOM.
    pub fn to_csv(&self) -> AppResult<Vec<u8>> {
        let failed = |e: csv::Error| AppError::Internal(format!("Export CSV impossible : {e}"));
        let mut writer = csv::WriterBuilder::new().delimiter(b';').from_writer(vec![0xEF, 0xBB, 0xBF]);
        writer.write_record(self.headers).map_err(failed)?;
        for row in self.rows {
            // Dans un CSV, pas de séparateur de milliers : Excel doit reconnaître un nombre.
            let record: Vec<String> = row
                .iter()
                .map(|cell| match cell {
                    Cell::Money { .. } => self.cell_text(cell).replace(' ', ""),
                    other => self.cell_text(other),
                })
                .collect();
            writer.write_record(&record).map_err(failed)?;
        }
        writer
            .into_inner()
            .map_err(|e| AppError::Internal(format!("Export CSV impossible : {e}")))
    }

    /// Classeur Excel : les montants et quantités sont de vrais nombres.
    pub fn to_xlsx(&self, path: &Path) -> AppResult<()> {
        let failed = |e: rust_xlsxwriter::XlsxError| AppError::Internal(format!("Export Excel impossible : {e}"));
        let mut workbook = Workbook::new();
        let sheet = workbook.add_worksheet();
        let bold = Format::new().set_bold();
        let money_format = Format::new().set_num_format(if self.currency_decimals == 3 { "#,##0.000" } else { "#,##0.00" });
        let scale = 10_f64.powi(self.currency_decimals as i32);

        sheet.write_string_with_format(0, 0, self.title, &bold).map_err(failed)?;
        sheet.write_string(1, 0, self.subtitle).map_err(failed)?;
        for (column, header) in self.headers.iter().enumerate() {
            sheet.write_string_with_format(3, column as u16, header, &bold).map_err(failed)?;
            sheet.set_column_width(column as u16, 18).map_err(failed)?;
        }
        for (index, row) in self.rows.iter().enumerate() {
            let line = 4 + index as u32;
            for (column, cell) in row.iter().enumerate() {
                let column = column as u16;
                match cell {
                    Cell::Money { money } => {
                        sheet.write_number_with_format(line, column, *money as f64 / scale, &money_format).map_err(failed)?;
                    }
                    Cell::Number(value) => {
                        sheet.write_number(line, column, *value).map_err(failed)?;
                    }
                    Cell::Text(text) => {
                        sheet.write_string(line, column, text).map_err(failed)?;
                    }
                    Cell::Empty => {}
                }
            }
        }
        workbook.save(path).map_err(failed)
    }

    /// PDF A4 : tableau en police à chasse fixe, nombres alignés à droite.
    pub fn to_pdf(&self) -> Vec<u8> {
        const LEFT: f32 = 40.0;
        const USABLE: f32 = 515.0;
        const SIZE: f32 = 7.5;
        const CHAR: f32 = SIZE * 0.6;
        const ROW: f32 = 12.0;
        let total_chars = (USABLE / CHAR) as usize;

        // Largeur de chaque colonne en caractères, réduite si le tableau dépasse la page.
        let columns = self.headers.len().max(1);
        let mut widths: Vec<usize> = self.headers.iter().map(|h| h.chars().count()).collect();
        for row in self.rows {
            for (column, cell) in row.iter().enumerate().take(columns) {
                widths[column] = widths[column].max(self.cell_text(cell).chars().count());
            }
        }
        let gaps = 2 * (columns - 1);
        while widths.iter().sum::<usize>() + gaps > total_chars {
            let widest = widths.iter().enumerate().max_by_key(|(_, w)| **w).map(|(i, _)| i).unwrap_or(0);
            if widths[widest] <= 6 {
                break;
            }
            widths[widest] -= 1;
        }
        let numeric: Vec<bool> = (0..columns)
            .map(|column| {
                self.rows.iter().any(|row| matches!(row.get(column), Some(Cell::Money { .. } | Cell::Number(_))))
            })
            .collect();
        let mut starts = Vec::with_capacity(columns);
        let mut x = LEFT;
        for width in &widths {
            starts.push(x);
            x += (*width + 2) as f32 * CHAR;
        }

        let mut pdf = Pdf::new();
        let draw_row = |pdf: &mut Pdf, y: f32, cells: &[String], bold: bool| {
            for (column, text) in cells.iter().enumerate().take(columns) {
                let text = truncate(text, widths[column]);
                if numeric[column] {
                    pdf.text_right(starts[column] + widths[column] as f32 * CHAR, y, SIZE, bold, &text);
                } else {
                    pdf.text(starts[column], y, SIZE, if bold { Font::MonoBold } else { Font::Mono }, &text);
                }
            }
        };
        let header_row = |pdf: &mut Pdf, y: f32| -> f32 {
            draw_row(pdf, y, self.headers, true);
            pdf.line(LEFT, y + 4.0, LEFT + USABLE, y + 4.0, 0.6);
            y + 16.0
        };

        pdf.text(LEFT, 50.0, 14.0, Font::Bold, &truncate(self.title, 60));
        pdf.text(LEFT, 66.0, 9.0, Font::Regular, &truncate(self.subtitle, 110));
        let mut y = header_row(&mut pdf, 92.0);
        for row in self.rows {
            if y > PAGE_HEIGHT - 50.0 {
                pdf.add_page();
                y = header_row(&mut pdf, 50.0);
            }
            let cells: Vec<String> = row.iter().map(|cell| self.cell_text(cell)).collect();
            draw_row(&mut pdf, y, &cells, false);
            y += ROW;
        }
        pdf.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::pdf::contains;

    fn sample_rows() -> Vec<Vec<Cell>> {
        vec![
            vec![Cell::Text("2026-11-26".into()), Cell::Number(3.0), Cell::Money { money: 1_250_500 }, Cell::Text("Câble; \"spécial\"".into())],
            vec![Cell::Text("2026-11-27".into()), Cell::Number(1.5), Cell::Money { money: 500 }, Cell::Empty],
        ]
    }

    fn headers() -> Vec<String> {
        ["Jour", "Ventes", "Total HT", "Note"].iter().map(|h| h.to_string()).collect()
    }

    #[test]
    fn cells_are_read_from_json() {
        let cells: Vec<Cell> = serde_json::from_str(r#"["texte", 3, 1.5, {"money": 12500}, null]"#).unwrap();
        assert!(matches!(cells[0], Cell::Text(ref t) if t == "texte"));
        assert!(matches!(cells[1], Cell::Number(n) if n == 3.0));
        assert!(matches!(cells[3], Cell::Money { money: 12_500 }));
        assert!(matches!(cells[4], Cell::Empty));
    }

    #[test]
    fn csv_is_ready_for_french_excel() {
        let (headers, rows) = (headers(), sample_rows());
        let table = Table { title: "Ventes", subtitle: "", headers: &headers, rows: &rows, currency_decimals: 3 };
        let bytes = table.to_csv().unwrap();
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF], "marque UTF-8 pour Excel");
        let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Jour;Ventes;Total HT;Note");
        // Montant sans séparateur de milliers, virgule décimale ; texte contenant « ; » protégé.
        assert_eq!(lines[1], "2026-11-26;3;1250,500;\"Câble; \"\"spécial\"\"\"");
        assert_eq!(lines[2], "2026-11-27;1,50;0,500;");
    }

    #[test]
    fn xlsx_file_is_written_and_readable() {
        use calamine::{DataType, Reader};
        let (headers, rows) = (headers(), sample_rows());
        let table = Table { title: "Ventes", subtitle: "Novembre 2026", headers: &headers, rows: &rows, currency_decimals: 3 };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rapport.xlsx");
        table.to_xlsx(&path).unwrap();

        let mut workbook = calamine::open_workbook_auto(&path).unwrap();
        let range = workbook.worksheet_range_at(0).unwrap().unwrap();
        let cell = |row: u32, column: u32| range.get_value((row, column)).map(|c| c.to_string()).unwrap_or_default();
        assert_eq!(cell(0, 0), "Ventes");
        assert_eq!(cell(3, 2), "Total HT");
        assert_eq!(cell(4, 0), "2026-11-26");
        // Le montant est un vrai nombre : 1 250 500 millimes = 1250,5.
        assert_eq!(range.get_value((4, 2)).and_then(|c| c.as_f64()), Some(1250.5));
        assert_eq!(range.get_value((5, 1)).and_then(|c| c.as_f64()), Some(1.5));
    }

    #[test]
    fn pdf_contains_the_table_and_paginates() {
        let headers = headers();
        let rows: Vec<Vec<Cell>> = (0..150)
            .map(|i| vec![Cell::Text(format!("Jour {i}")), Cell::Number(i as f64), Cell::Money { money: 1_000 * i }, Cell::Empty])
            .collect();
        let table = Table { title: "Ventes par jour", subtitle: "Du 01/11/2026 au 30/11/2026", headers: &headers, rows: &rows, currency_decimals: 3 };
        let bytes = table.to_pdf();
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(contains(&bytes, "Ventes par jour"));
        assert!(contains(&bytes, "(Jour 149)"));
        assert!(contains(&bytes, "(149,000)"));
        assert!(contains(&bytes, "/Count 3"));
    }
}
