//! Rich document model and tolerant parsers for DOCX and ODT.
//!
//! Preserves headings, bold/italic/underline/strikethrough/color/highlight runs,
//! paragraph alignment, bullet/numbered lists, real visual tables (with shading
//! and column spans), page breaks, and embedded images.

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

#[derive(Debug, Clone, Default)]
pub struct RunStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Font size in points (`None` inherits paragraph / default 11 pt).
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
    /// List bullet or number prefix (e.g. "•" or "1.").
    pub list_marker: Option<String>,
    /// Nesting level for indented lists or quotes (0..=6).
    pub indent_level: u8,
    /// Optional paragraph background shading (RGB).
    pub shading: Option<[u8; 3]>,
    pub space_before_pt: f32,
    pub space_after_pt: f32,
    pub runs: Vec<TextRun>,
}

impl Paragraph {
    pub fn is_empty(&self) -> bool {
        self.runs.iter().all(|r| r.text.is_empty())
    }
}

#[derive(Debug, Clone, Default)]
pub struct TableCell {
    pub col_span: usize,
    pub shading: Option<[u8; 3]>,
    pub paragraphs: Vec<Paragraph>,
}

#[derive(Debug, Clone, Default)]
pub struct TableRow {
    pub is_header: bool,
    pub cells: Vec<TableCell>,
}

#[derive(Debug, Clone, Default)]
pub struct Table {
    pub rows: Vec<TableRow>,
    pub col_count: usize,
}

#[derive(Debug, Clone)]
pub enum DocBlock {
    Paragraph(Paragraph),
    Table(Table),
    Image { name: String, bytes: Vec<u8> },
    PageBreak,
}

#[derive(Debug, Clone)]
pub struct RichDocument {
    pub blocks: Vec<DocBlock>,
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
