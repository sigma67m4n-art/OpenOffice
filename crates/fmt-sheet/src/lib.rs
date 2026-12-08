//! Parses spreadsheets (XLSX, XLS, XLSB, ODS, CSV, TSV) into a styled grid
//! model with ECMA-376 / MS-XLS BIFF8 fills, borders, fonts, number formats,
//! alignments, wrapped text, variable row heights, freeze panes, and merges.

mod numfmt;
mod xls_style;
mod xlsx_style;

use std::collections::HashMap;
use std::io::Cursor;

use calamine::{open_workbook_auto_from_rs, Data, Reader};
use guard::Limits;
use sniff::FileKind;

const MAX_ROWS_PER_SHEET: usize = 25_000;
const MAX_COLS_PER_SHEET: usize = 256;
const MAX_TOTAL_CELLS: usize = 400_000;
const DEFAULT_ROW_HEIGHT_PT: f32 = 22.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellAlign {
    #[default]
    Auto,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellVAlign {
    Top,
    Center,
    #[default]
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BorderStyle {
    #[default]
    None,
    Thin,
    Medium,
    Thick,
    Double,
    Dashed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BorderEdge {
    pub style: BorderStyle,
    pub color: Option<[u8; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellBorders {
    pub top: BorderEdge,
    pub bottom: BorderEdge,
    pub left: BorderEdge,
    pub right: BorderEdge,
}

impl CellBorders {
    pub fn is_empty(&self) -> bool {
        self.top.style == BorderStyle::None
            && self.bottom.style == BorderStyle::None
            && self.left.style == BorderStyle::None
            && self.right.style == BorderStyle::None
    }
}

#[derive(Debug, Clone, Default)]
pub struct CellStyle {
    pub bold: bool,
    pub italic: bool,
    pub font_size_pt: Option<f32>,
    pub fill: Option<[u8; 3]>,
    pub fg: Option<[u8; 3]>,
    pub align: CellAlign,
    pub valign: CellVAlign,
    pub wrap_text: bool,
    pub borders: CellBorders,
    pub num_fmt_id: Option<u32>,
    pub num_fmt: Option<String>,
}

impl CellStyle {
    pub fn is_styled(&self) -> bool {
        self.bold
            || self.italic
            || self.font_size_pt.is_some()
            || self.fill.is_some()
            || self.fg.is_some()
            || self.align != CellAlign::Auto
            || self.valign != CellVAlign::Bottom
            || self.wrap_text
            || !self.borders.is_empty()
            || self.num_fmt_id.is_some()
            || self.num_fmt.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergedRange {
    pub r0: usize,
    pub c0: usize,
    pub r1: usize,
    pub c1: usize,
}

#[derive(Debug, Clone)]
pub struct Cell {
    pub text: String,
    pub align_right: bool,
    pub style: CellStyle,
}

#[derive(Debug, Clone)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
    pub col_count: usize,
    pub col_widths: Vec<f32>,
    pub row_heights: Vec<f32>,
    pub row_offset: usize,
    pub col_offset: usize,
    pub frozen_rows: usize,
    pub frozen_cols: usize,
    pub show_gridlines: bool,
    pub merges: Vec<MergedRange>,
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

pub(crate) struct SheetExtras {
    pub styles: HashMap<(usize, usize), CellStyle>,
    pub merges: Vec<MergedRange>,
    pub col_widths: HashMap<usize, f32>,
    pub row_heights: HashMap<usize, f32>,
    pub default_row_height: f32,
    pub frozen_rows: usize,
    pub frozen_cols: usize,
    pub show_gridlines: bool,
}

impl Default for SheetExtras {
    fn default() -> Self {
        SheetExtras {
            styles: HashMap::new(),
            merges: Vec::new(),
            col_widths: HashMap::new(),
            row_heights: HashMap::new(),
            default_row_height: DEFAULT_ROW_HEIGHT_PT,
            frozen_rows: 0,
            frozen_cols: 0,
            show_gridlines: true,
        }
    }
}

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
        FileKind::Xlsx | FileKind::Xls | FileKind::Ods => parse_calamine(kind, bytes),
        _ => Err(SheetError::Parse("unsupported spreadsheet format".into())),
    }
}

fn parse_calamine(kind: FileKind, bytes: &[u8]) -> Result<Workbook, SheetError> {
    let mut wb = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|e| SheetError::Parse(e.to_string()))?;

    let extras_map = match kind {
        FileKind::Xlsx => xlsx_style::extract_xlsx_extras(bytes),
        FileKind::Xls => xls_style::extract_xls_extras(bytes),
        _ => HashMap::new(),
    };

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

        let extras = extras_map.get(&name);
        let (raw_r0, raw_c0) = range.start().unwrap_or((0, 0));
        let raw_r0 = raw_r0 as usize;
        let raw_c0 = raw_c0 as usize;

        // Include small leading blank margins verbatim so column A & row 1 align with Excel.
        let (row_offset, col_offset, pad_r, pad_c) = if raw_r0 <= 32 && raw_c0 <= 16 {
            (0usize, 0usize, raw_r0, raw_c0)
        } else {
            (raw_r0, raw_c0, 0usize, 0usize)
        };

        let mut rows = Vec::new();
        let mut col_count = 0usize;
        let mut col_chars: Vec<usize> = Vec::new();

        for r_idx in 0..pad_r {
            let abs_r = row_offset + r_idx;
            let needed_cols = pad_c.max(1);
            col_count = col_count.max(needed_cols);
            if col_chars.len() < col_count {
                col_chars.resize(col_count, 4);
            }
            let row_cells = (0..needed_cols)
                .map(|c_idx| {
                    let style = extras
                        .and_then(|ex| ex.styles.get(&(abs_r, col_offset + c_idx)).cloned())
                        .unwrap_or_default();
                    Cell {
                        text: String::new(),
                        align_right: false,
                        style,
                    }
                })
                .collect();
            rows.push(row_cells);
        }

        for (r_idx, row) in range.rows().enumerate() {
            let grid_r = pad_r + r_idx;
            if grid_r >= MAX_ROWS_PER_SHEET || total_cells >= MAX_TOTAL_CELLS {
                truncated = true;
                break;
            }
            let take_cols = (pad_c + row.len()).min(MAX_COLS_PER_SHEET);
            if pad_c + row.len() > MAX_COLS_PER_SHEET {
                truncated = true;
            }
            col_count = col_count.max(take_cols);
            if col_chars.len() < col_count {
                col_chars.resize(col_count, 4);
            }

            let abs_r = row_offset + grid_r;
            let mut cells = Vec::with_capacity(take_cols);

            for c_idx in 0..pad_c.min(take_cols) {
                let style = extras
                    .and_then(|ex| ex.styles.get(&(abs_r, col_offset + c_idx)).cloned())
                    .unwrap_or_default();
                cells.push(Cell {
                    text: String::new(),
                    align_right: false,
                    style,
                });
            }

            for (raw_c, data) in row.iter().take(take_cols.saturating_sub(pad_c)).enumerate() {
                let c_idx = pad_c + raw_c;
                let abs_c = col_offset + c_idx;
                let style = extras
                    .and_then(|ex| ex.styles.get(&(abs_r, abs_c)).cloned())
                    .unwrap_or_default();
                let (text, align_right) = format_data(data, &style);
                if let Some(slot) = col_chars.get_mut(c_idx) {
                    let len = text
                        .lines()
                        .map(|l| l.chars().count())
                        .max()
                        .unwrap_or(0)
                        .min(36);
                    if len > *slot {
                        *slot = len;
                    }
                }
                cells.push(Cell {
                    text,
                    align_right,
                    style,
                });
                total_cells += 1;
            }
            rows.push(cells);
        }

        // Ensure merged ranges that extend past value columns don't get clipped.
        if let Some(ex) = extras {
            let merge_max_c = ex
                .merges
                .iter()
                .filter(|m| m.c1 >= col_offset)
                .map(|m| m.c1 - col_offset + 1)
                .max()
                .unwrap_or(0)
                .min(MAX_COLS_PER_SHEET);
            if merge_max_c > col_count {
                col_count = merge_max_c;
                col_chars.resize(col_count, 4);
            }
        }

        // Normalize all rows to `col_count` so blank styled cells and right-side merges work seamlessly.
        for (grid_r, row_vec) in rows.iter_mut().enumerate() {
            if row_vec.len() < col_count {
                let abs_r = row_offset + grid_r;
                for c_idx in row_vec.len()..col_count {
                    let style = extras
                        .and_then(|ex| ex.styles.get(&(abs_r, col_offset + c_idx)).cloned())
                        .unwrap_or_default();
                    row_vec.push(Cell {
                        text: String::new(),
                        align_right: false,
                        style,
                    });
                }
            }
        }

        let has_explicit_styles = extras.is_some_and(|ex| !ex.styles.is_empty());
        if !has_explicit_styles {
            style_inferred_header(&mut rows);
        }

        let col_widths: Vec<f32> = col_chars
            .into_iter()
            .enumerate()
            .map(|(c_idx, chars)| {
                let abs_c = col_offset + c_idx;
                if let Some(&w) = extras.and_then(|ex| ex.col_widths.get(&abs_c)) {
                    w
                } else {
                    ((chars as f32) * 8.5 + 24.0).clamp(64.0, 260.0)
                }
            })
            .collect();

        let default_rh = extras
            .map(|ex| ex.default_row_height.clamp(16.0, 120.0))
            .unwrap_or(DEFAULT_ROW_HEIGHT_PT);
        let row_heights: Vec<f32> = (0..rows.len())
            .map(|grid_r| {
                let abs_r = row_offset + grid_r;
                extras
                    .and_then(|ex| ex.row_heights.get(&abs_r).copied())
                    .map(|pt| (pt * 1.45).clamp(22.0, 320.0))
                    .unwrap_or((default_rh * 1.45).clamp(26.0, 96.0))
            })
            .collect();

        let merges: Vec<MergedRange> = extras
            .map(|ex| {
                ex.merges
                    .iter()
                    .filter_map(|m| {
                        if m.r1 < row_offset || m.c1 < col_offset {
                            return None;
                        }
                        Some(MergedRange {
                            r0: m.r0.saturating_sub(row_offset),
                            c0: m.c0.saturating_sub(col_offset),
                            r1: m.r1.saturating_sub(row_offset),
                            c1: m.c1.saturating_sub(col_offset),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        sheets.push(Sheet {
            name,
            rows,
            col_count,
            col_widths,
            row_heights,
            row_offset,
            col_offset,
            frozen_rows: extras
                .map(|ex| ex.frozen_rows.saturating_sub(row_offset))
                .unwrap_or(0),
            frozen_cols: extras
                .map(|ex| ex.frozen_cols.saturating_sub(col_offset))
                .unwrap_or(0),
            show_gridlines: extras.is_none_or(|ex| ex.show_gridlines),
            merges,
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

fn style_inferred_header(rows: &mut [Vec<Cell>]) {
    let (Some(first), Some(second)) = (rows.first(), rows.get(1)) else {
        return;
    };
    let first_non_empty = first.iter().filter(|c| !c.text.trim().is_empty()).count();
    let first_has_numbers = first.iter().any(|c| c.align_right);
    let second_has_numbers = second.iter().any(|c| c.align_right);
    if first_non_empty >= 2 && !first_has_numbers && second_has_numbers {
        if let Some(row0) = rows.first_mut() {
            for cell in row0.iter_mut() {
                cell.style.bold = true;
            }
        }
    }
}

fn format_data(data: &Data, style: &CellStyle) -> (String, bool) {
    let fmt_id = style.num_fmt_id;
    let fmt_code = style.num_fmt.as_deref();
    match data {
        Data::Empty => (String::new(), false),
        Data::String(s) => (s.clone(), false),
        Data::Int(i) => {
            if let Some(s) = numfmt::format_number(*i as f64, fmt_id, fmt_code) {
                (s, true)
            } else {
                (i.to_string(), true)
            }
        }
        Data::Float(f) => {
            if let Some(s) = numfmt::format_number(*f, fmt_id, fmt_code) {
                (s, true)
            } else if f.fract().abs() < 1e-9 && f.abs() < 1e15 {
                (format!("{f:.0}"), true)
            } else {
                let s = format!("{f:.6}");
                let trimmed = s.trim_end_matches('0').trim_end_matches('.');
                (trimmed.to_owned(), true)
            }
        }
        Data::Bool(b) => (if *b { "TRUE" } else { "FALSE" }.to_owned(), false),
        Data::DateTime(dt) => {
            let pat = fmt_code.unwrap_or("yyyy-mm-dd hh:mm");
            if fmt_code.is_some() || fmt_id.is_some() {
                let used = if fmt_code.is_some() {
                    pat
                } else {
                    match fmt_id {
                        Some(15..=22 | 45..=47) => pat,
                        _ => "yyyy-mm-dd hh:mm",
                    }
                };
                if let Some(s) = numfmt::format_number(dt.as_f64(), fmt_id, Some(used)) {
                    return (s, true);
                }
            }
            (
                numfmt::format_excel_serial_with_pattern(dt.as_f64(), "yyyy-mm-dd hh:mm"),
                true,
            )
        }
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

    style_inferred_header(&mut rows);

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
    let row_heights = vec![34.0; rows.len()];

    Ok(Workbook {
        sheets: vec![Sheet {
            name: "Sheet 1".to_owned(),
            rows,
            col_count,
            col_widths,
            row_heights,
            row_offset: 0,
            col_offset: 0,
            frozen_rows: 0,
            frozen_cols: 0,
            show_gridlines: true,
            merges: Vec::new(),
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
        style: CellStyle::default(),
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

/// Standard MS-XLS BIFF8 palette (indices 8..63) + built-in 0..7 + black/white sentinel 64/65.
pub(crate) fn biff8_indexed_color(idx: usize) -> Option<[u8; 3]> {
    const BIFF8_STD: [[u8; 3]; 64] = [
        [0, 0, 0],       // 0
        [255, 255, 255], // 1
        [255, 0, 0],     // 2
        [0, 255, 0],     // 3
        [0, 0, 255],     // 4
        [255, 255, 0],   // 5
        [255, 0, 255],   // 6
        [0, 255, 255],   // 7
        [0, 0, 0],       // 8
        [255, 255, 255], // 9
        [255, 0, 0],     // 10
        [0, 255, 0],     // 11
        [0, 0, 255],     // 12
        [255, 255, 0],   // 13
        [255, 0, 255],   // 14
        [0, 255, 255],   // 15
        [128, 0, 0],     // 16
        [0, 128, 0],     // 17
        [0, 0, 128],     // 18
        [128, 128, 0],   // 19
        [128, 0, 128],   // 20
        [0, 128, 128],   // 21
        [192, 192, 192], // 22
        [128, 128, 128], // 23
        [153, 153, 255], // 24
        [153, 51, 102],  // 25
        [255, 255, 204], // 26
        [204, 255, 255], // 27
        [102, 0, 102],   // 28
        [255, 128, 128], // 29
        [0, 102, 204],   // 30
        [204, 204, 255], // 31
        [0, 0, 128],     // 32
        [255, 0, 255],   // 33
        [255, 255, 0],   // 34
        [0, 255, 255],   // 35
        [128, 0, 128],   // 36
        [128, 0, 0],     // 37
        [0, 128, 128],   // 38
        [0, 0, 255],     // 39
        [0, 204, 255],   // 40
        [204, 255, 255], // 41
        [204, 255, 204], // 42
        [255, 255, 153], // 43
        [153, 204, 255], // 44
        [255, 153, 204], // 45
        [204, 153, 255], // 46
        [255, 204, 153], // 47
        [51, 102, 255],  // 48
        [51, 204, 204],  // 49
        [153, 204, 0],   // 50
        [255, 204, 0],   // 51
        [255, 153, 0],   // 52
        [255, 102, 0],   // 53
        [102, 102, 153], // 54
        [150, 150, 150], // 55
        [0, 51, 102],    // 56
        [51, 153, 102],  // 57
        [0, 51, 0],      // 58
        [51, 51, 0],     // 59
        [153, 51, 0],    // 60
        [153, 51, 102],  // 61
        [51, 51, 153],   // 62
        [51, 51, 51],    // 63
    ];
    if idx == 64 || idx == 65 || idx == 0x7FFF {
        return None;
    }
    BIFF8_STD.get(idx).copied()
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
    fn formats_excel_serial_dates() {
        assert_eq!(
            numfmt::format_excel_serial_with_pattern(45321.0, "yyyy-mm-dd"),
            "2024-01-30"
        );
        assert_eq!(
            numfmt::format_excel_serial_with_pattern(45321.5, "yyyy-mm-dd hh:mm"),
            "2024-01-30 12:00"
        );
    }

    #[test]
    fn parses_quoted_csv_and_styles_header() {
        let csv = b"Item,Qty,Price\n\"Notebook, A5\",12,4.50\nPen,40,1.25\n";
        let wb = parse(FileKind::Csv, csv, &Limits::default()).unwrap();
        let sheet = wb.sheets.first().unwrap();
        assert_eq!(sheet.rows.len(), 3);
        assert!(sheet.rows.first().unwrap().first().unwrap().style.bold);
        assert_eq!(
            sheet.rows.get(1).unwrap().first().unwrap().text,
            "Notebook, A5"
        );
    }
}
