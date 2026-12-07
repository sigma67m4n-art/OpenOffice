//! Pulls readable text out of any supported file, tolerating damage.
//!
//! This is the safety net under the real renderers: when a layout engine fails
//! or is not written yet, the viewer still shows the words.

mod decode;
mod legacy;
mod rtf;
mod sink;
mod xml;
mod zipread;

pub use decode::decode_text;
use guard::Limits;
use sniff::FileKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionLabel {
    None,
    Sheet(usize),
    Slide(usize),
}

#[derive(Debug, Clone)]
pub enum Block {
    Text(String),
    Image { name: String, bytes: Vec<u8> },
}

#[derive(Debug, Clone)]
pub struct Section {
    pub label: SectionLabel,
    pub text: String,
    pub blocks: Vec<Block>,
}

impl Section {
    pub fn text_only(label: SectionLabel, text: String) -> Self {
        let blocks = if text.is_empty() {
            Vec::new()
        } else {
            vec![Block::Text(text.clone())]
        };
        Section {
            label,
            text,
            blocks,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Extracted {
    pub sections: Vec<Section>,
    /// Part of the file could not be read; what is here is still correct.
    pub partial: bool,
    /// Text was cut at `Limits::max_text_chars`.
    pub truncated: bool,
    /// Text came from a byte-level scan, so order and spacing may be off.
    pub rough: bool,
}

impl Extracted {
    pub fn is_empty(&self) -> bool {
        self.sections
            .iter()
            .all(|s| s.text.trim().is_empty() && s.blocks.is_empty())
    }

    pub fn char_count(&self) -> usize {
        self.sections.iter().map(|s| s.text.chars().count()).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractError {
    /// The container (ZIP or CFB) could not be opened at all.
    Container(String),
    /// A part inflated past the zip-bomb limits.
    TooLarge,
    /// The format has no text extractor (PDF until its renderer lands).
    Unsupported,
}

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtractError::Container(e) => write!(f, "cannot open container: {e}"),
            ExtractError::TooLarge => write!(f, "content exceeds size limits"),
            ExtractError::Unsupported => write!(f, "no text extractor for this format"),
        }
    }
}

impl std::error::Error for ExtractError {}

pub fn extract(kind: FileKind, bytes: &[u8], limits: &Limits) -> Result<Extracted, ExtractError> {
    match kind {
        FileKind::Txt | FileKind::Csv | FileKind::Unknown => {
            let mut sink = sink::Sink::new(limits.max_text_chars);
            sink.push(&decode_text(bytes));
            Ok(single(sink, false))
        }
        FileKind::Rtf => Ok(single(rtf::to_text(bytes, limits.max_text_chars), false)),
        FileKind::Docx => xml::docx(bytes, limits),
        FileKind::Pptx => xml::pptx(bytes, limits),
        FileKind::Xlsx => xml::xlsx(bytes, limits),
        FileKind::Odt | FileKind::Ods | FileKind::Odp => xml::odf(kind, bytes, limits),
        FileKind::Doc | FileKind::Xls | FileKind::Ppt => legacy::scan(kind, bytes, limits),
        FileKind::Pdf | FileKind::EncryptedOffice => Err(ExtractError::Unsupported),
    }
}

fn single(sink: sink::Sink, partial: bool) -> Extracted {
    let truncated = sink.truncated();
    Extracted {
        sections: vec![Section::text_only(SectionLabel::None, sink.finish())],
        partial,
        truncated,
        rough: false,
    }
}
