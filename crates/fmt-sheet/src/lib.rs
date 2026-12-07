//! Parses spreadsheets (XLSX, XLS, XLSB, ODS, CSV, TSV) into a lightweight
//! grid model with per-sheet tabs, right-aligned numbers, and column widths.

use std::io::Cursor;

use calamine::{open_workbook_auto_from_rs, Data, Reader};
use guard::Limits;
use sniff::FileKind;

const MAX_ROWS_PER_SHEET: usize = 25_000;
const MAX_COLS_PER_SHEET: usize = 256;
const MAX_TOTAL_CELLS: usize = 400_000;

#[derive(Debug, Clone)]
pub struct Cell {
    pub text: String,
    pub align_right: bool,
}

#[derive(Debug, Clone)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
    pub col_count: usize,
    pub col_widths: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
    pub partial: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SheetError {
    Parse(String),
    Empty,
}

impl std::fmt::Display for SheetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SheetError::Parse(msg) => write!(f, "spreadsheet parse error: {msg}"),
            SheetError::Empty => write!(f, "workbook contains no sheets"),
        }
    }
}

impl std::error::Error for SheetError {}

/// Converts a 0-based column index to spreadsheet letters (0 -> "A", 26 -> "AA").
pub fn col_label(mut idx: usize) -> String {
    let mut chars = Vec::new();
    loop {
        let rem = (idx % 26) as u8;
        chars.push((b'A' + rem) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    chars.reverse();
    chars.into_iter().collect()
}

pub fn parse(kind: FileKind, bytes: &[u8], _limits: &Limits) -> Result<Workbook, SheetError> {
    match kind {
        FileKind::Csv => parse_csv(bytes),
        FileKind::Xlsx | FileKind::Xls | FileKind::Ods => parse_calamine(bytes),
        _ => Err(SheetError::Parse("unsupported spreadsheet format".into())),
    }
}

fn parse_calamine(bytes: &[u8]) -> Result<Workbook, SheetError> {
    let mut wb = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|e| SheetError::Parse(e.to_string()))?;

    let names: Vec<String> = wb.sheet_names().to_vec();
    if names.is_empty() {
        return Err(SheetError::Empty);
    }

    let mut sheets = Vec::with_capacity(names.len());
    let mut partial = false;
    let mut truncated = false;
    let mut total_cells = 0usize;

    for name in names {
        let range = match wb.worksheet_range(&name) {
            Ok(r) => r,
            Err(_) => {
                partial = true;
                continue;
            }
        };

        let mut rows = Vec::new();
        let mut col_count = 0usize;
        let mut col_chars: Vec<usize> = Vec::new();

        for (r_idx, row) in range.rows().enumerate() {
            if r_idx >= MAX_ROWS_PER_SHEET || total_cells >= MAX_TOTAL_CELLS {
                truncated = true;
                break;
            }
            let take_cols = row.len().min(MAX_COLS_PER_SHEET);
            if row.len() > MAX_COLS_PER_SHEET {
                truncated = true;
            }
            col_count = col_count.max(take_cols);
            if col_chars.len() < col_count {
                col_chars.resize(col_count, 4);
            }

            let mut cells = Vec::with_capacity(take_cols);
            for (c_idx, data) in row.iter().take(take_cols).enumerate() {
                let (text, align_right) = format_data(data);
                if let Some(slot) = col_chars.get_mut(c_idx) {
                    let len = text.chars().count().min(32);
                    if len > *slot {
                        *slot = len;
                    }
                }
                cells.push(Cell { text, align_right });
                total_cells += 1;
            }
            rows.push(cells);
        }

        let col_widths = col_chars
            .into_iter()
            .map(|chars| ((chars as f32) * 8.5 + 24.0).clamp(72.0, 260.0))
            .collect();

        sheets.push(Sheet {
            name,
            rows,
            col_count,
            col_widths,
        });
    }

    if sheets.is_empty() {
        return Err(SheetError::Empty);
    }

    Ok(Workbook {
        sheets,
        partial,
        truncated,
    })
}

fn format_data(data: &Data) -> (String, bool) {
    match data {
        Data::Empty => (String::new(), false),
        Data::String(s) => (s.clone(), false),
        Data::Int(i) => (i.to_string(), true),
        Data::Float(f) => {
            if (f.fract()).abs() < 1e-9 && f.abs() < 1e15 {
                (format!("{f:.0}"), true)
            } else {
                let s = format!("{f:.6}");
                let trimmed = s.trim_end_matches('0').trim_end_matches('.');
                (trimmed.to_owned(), true)
            }
        }
        Data::Bool(b) => (if *b { "TRUE" } else { "FALSE" }.to_owned(), false),
        Data::DateTime(dt) => (format!("{dt}"), true),
        Data::DateTimeIso(s) | Data::DurationIso(s) => (s.clone(), true),
        Data::Error(e) => (format!("#{e:?}"), false),
    }
}

fn parse_csv(bytes: &[u8]) -> Result<Workbook, SheetError> {
    let text = extract::decode_text(bytes);
    if text.trim().is_empty() {
        return Err(SheetError::Empty);
    }

    let delim = detect_delimiter(&text);
    let mut rows = Vec::new();
    let mut current_row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut truncated = false;
    let mut total_cells = 0usize;

    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            in_quotes = true;
        } else if c == delim {
            if current_row.len() < MAX_COLS_PER_SHEET {
                current_row.push(make_csv_cell(std::mem::take(&mut field)));
                total_cells += 1;
            } else {
                field.clear();
                truncated = true;
            }
        } else if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            if !field.is_empty() || !current_row.is_empty() {
                if current_row.len() < MAX_COLS_PER_SHEET {
                    current_row.push(make_csv_cell(std::mem::take(&mut field)));
                    total_cells += 1;
                } else {
                    field.clear();
                }
                rows.push(std::mem::take(&mut current_row));
                if rows.len() >= MAX_ROWS_PER_SHEET || total_cells >= MAX_TOTAL_CELLS {
                    truncated = true;
                    break;
                }
            }
        } else {
            field.push(c);
        }
    }

    if !truncated && (!field.is_empty() || !current_row.is_empty()) {
        if current_row.len() < MAX_COLS_PER_SHEET {
            current_row.push(make_csv_cell(field));
        }
        rows.push(current_row);
    }

    if rows.is_empty() {
        return Err(SheetError::Empty);
    }

    let col_count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut col_chars = vec![4usize; col_count];
    for row in &rows {
        for (c_idx, cell) in row.iter().enumerate() {
            if let Some(slot) = col_chars.get_mut(c_idx) {
                let len = cell.text.chars().count().min(32);
                if len > *slot {
                    *slot = len;
                }
            }
        }
    }
    let col_widths = col_chars
        .into_iter()
        .map(|chars| ((chars as f32) * 8.5 + 24.0).clamp(72.0, 260.0))
        .collect();

    Ok(Workbook {
        sheets: vec![Sheet {
            name: "Sheet 1".to_owned(),
            rows,
            col_count,
            col_widths,
        }],
        partial: false,
        truncated,
    })
}

fn make_csv_cell(raw: String) -> Cell {
    let trimmed = raw.trim();
    let numeric =
        !trimmed.is_empty() && trimmed.replace([',', '%', '$'], "").parse::<f64>().is_ok();
    Cell {
        text: raw,
        align_right: numeric,
    }
}

fn detect_delimiter(text: &str) -> char {
    let first_line = text.lines().next().unwrap_or_default();
    let tabs = first_line.matches('\t').count();
    let semis = first_line.matches(';').count();
    let commas = first_line.matches(',').count();
    if tabs > commas && tabs >= semis {
        '\t'
    } else if semis > commas {
        ';'
    } else {
        ','
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn column_labels_follow_excel_order() {
        assert_eq!(col_label(0), "A");
        assert_eq!(col_label(25), "Z");
        assert_eq!(col_label(26), "AA");
        assert_eq!(col_label(27), "AB");
    }

    #[test]
    fn parses_quoted_csv_and_aligns_numbers() {
        let csv = b"Item,Qty,Price\n\"Notebook, A5\",12,4.50\nPen,40,1.25\n";
        let wb = parse(FileKind::Csv, csv, &Limits::default()).unwrap();
        let sheet = wb.sheets.first().unwrap();
        assert_eq!(sheet.rows.len(), 3);
        assert_eq!(sheet.col_count, 3);
        assert_eq!(
            sheet.rows.get(1).unwrap().first().unwrap().text,
            "Notebook, A5"
        );
        assert!(!sheet.rows.get(1).unwrap().first().unwrap().align_right);
        assert!(sheet.rows.get(1).unwrap().get(1).unwrap().align_right);
    }
}
