//! Rich document model and tolerant parsers for DOCX and ODT.
//!
//! Preserves ECMA-376 WordprocessingML theme colors, inherited style chains,
//! multi-level numbering, page setup, headers/footers, paragraph indents/borders,
//! measured tables (grid widths, border overrides, vertical merges, inline cell
//! images), page breaks, and sized embedded images.

mod docx;
mod odf;

use guard::Limits;
use sniff::FileKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellVAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BorderKind {
    #[default]
    None,
    Single,
    Double,
    Dashed,
    Thick,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BorderSide {
    pub kind: BorderKind,
    pub width_pt: f32,
    pub color: Option<[u8; 3]>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BoxBorders {
    pub top: Option<BorderSide>,
    pub bottom: Option<BorderSide>,
    pub left: Option<BorderSide>,
    pub right: Option<BorderSide>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TableBorders {
    pub top: Option<BorderSide>,
    pub bottom: Option<BorderSide>,
    pub left: Option<BorderSide>,
    pub right: Option<BorderSide>,
    pub inside_h: Option<BorderSide>,
    pub inside_v: Option<BorderSide>,
    /// True when the DOCX `<w:tblBorders>` or `<w:tblStyle>` explicitly set borders
    /// (including explicit `val="none"` borderless layout tables).
    pub explicit: bool,
}

#[derive(Debug, Clone)]
pub struct PageSetup {
    pub width_pt: f32,
    pub height_pt: f32,
    pub margin_top_pt: f32,
    pub margin_bottom_pt: f32,
    pub margin_left_pt: f32,
    pub margin_right_pt: f32,
}

impl Default for PageSetup {
    fn default() -> Self {
        PageSetup {
            width_pt: 612.0,
            height_pt: 792.0,
            margin_top_pt: 72.0,
            margin_bottom_pt: 72.0,
            margin_left_pt: 72.0,
            margin_right_pt: 72.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RunStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub caps: bool,
    /// Font size in points (`None` inherits document default).
    pub size_pt: Option<f32>,
    /// RGB text color.
    pub color: Option<[u8; 3]>,
    /// RGB highlight/background color.
    pub highlight: Option<[u8; 3]>,
}

#[derive(Debug, Clone)]
pub struct TextRun {
    pub text: String,
    pub style: RunStyle,
}

#[derive(Debug, Clone, Default)]
pub struct Paragraph {
    pub align: Align,
    /// 1..=6 for headings, 0 for body text.
    pub heading: u8,
    /// List bullet or number prefix (e.g. "•", "1.", "1.2.").
    pub list_marker: Option<String>,
    /// Nesting level for indented lists or quotes (0..=6).
    pub indent_level: u8,
    pub indent_left_pt: f32,
    pub indent_right_pt: f32,
    /// Positive for first-line indent, negative for hanging indent.
    pub first_line_pt: f32,
    pub line_spacing: Option<f32>,
    /// Optional paragraph background shading (RGB).
    pub shading: Option<[u8; 3]>,
    pub borders: BoxBorders,
    pub space_before_pt: f32,
    pub space_after_pt: f32,
    pub runs: Vec<TextRun>,
}

impl Paragraph {
    pub fn is_empty(&self) -> bool {
        self.runs.iter().all(|r| r.text.is_empty())
    }
}

#[derive(Debug, Clone)]
pub struct DocImage {
    pub name: String,
    pub bytes: Vec<u8>,
    pub width_pt: Option<f32>,
    pub height_pt: Option<f32>,
}

#[derive(Debug, Clone)]
pub enum CellContent {
    Paragraph(Paragraph),
    Image(DocImage),
}

#[derive(Debug, Clone, Default)]
pub struct TableCell {
    pub col_span: usize,
    pub v_merge_continue: bool,
    pub width_pt: Option<f32>,
    pub shading: Option<[u8; 3]>,
    pub borders: BoxBorders,
    pub valign: CellVAlign,
    pub content: Vec<CellContent>,
}

#[derive(Debug, Clone, Default)]
pub struct TableRow {
    pub is_header: bool,
    pub cells: Vec<TableCell>,
}

#[derive(Debug, Clone)]
pub struct Table {
    pub rows: Vec<TableRow>,
    pub col_count: usize,
    pub col_widths_pt: Vec<f32>,
    pub borders: TableBorders,
    pub cell_margin_x_pt: f32,
    pub cell_margin_y_pt: f32,
}

impl Default for Table {
    fn default() -> Self {
        Table {
            rows: Vec::new(),
            col_count: 0,
            col_widths_pt: Vec::new(),
            borders: TableBorders::default(),
            cell_margin_x_pt: 5.4,
            cell_margin_y_pt: 2.5,
        }
    }
}

#[derive(Debug, Clone)]
pub enum DocBlock {
    Paragraph(Paragraph),
    Table(Table),
    Image(DocImage),
    PageBreak,
}

#[derive(Debug, Clone)]
pub struct RichDocument {
    pub blocks: Vec<DocBlock>,
    pub header: Vec<Paragraph>,
    pub footer: Vec<Paragraph>,
    pub page_setup: PageSetup,
    pub default_size_pt: f32,
    pub partial: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocError {
    Container(String),
    TooLarge,
    Empty,
    Unsupported,
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocError::Container(e) => write!(f, "cannot open document: {e}"),
            DocError::TooLarge => write!(f, "document exceeds safety limits"),
            DocError::Empty => write!(f, "document is empty"),
            DocError::Unsupported => write!(f, "unsupported document format"),
        }
    }
}

impl std::error::Error for DocError {}

pub fn parse(kind: FileKind, bytes: &[u8], limits: &Limits) -> Result<RichDocument, DocError> {
    match kind {
        FileKind::Docx => docx::parse(bytes, limits),
        FileKind::Odt => odf::parse(bytes, limits),
        _ => Err(DocError::Unsupported),
    }
}

pub(crate) fn parse_hex_rgb(raw: &str) -> Option<[u8; 3]> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() != 6 || s.eq_ignore_ascii_case("auto") {
        return None;
    }
    let r = u8::from_str_radix(s.get(0..2)?, 16).ok()?;
    let g = u8::from_str_radix(s.get(2..4)?, 16).ok()?;
    let b = u8::from_str_radix(s.get(4..6)?, 16).ok()?;
    Some([r, g, b])
}

pub(crate) fn local_name(bytes: &[u8]) -> &[u8] {
    match bytes.iter().rposition(|&b| b == b':') {
        Some(pos) => bytes.get(pos + 1..).unwrap_or(bytes),
        None => bytes,
    }
}
