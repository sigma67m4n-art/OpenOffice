//! Coordinates format detection, guarded parsing, and the fallback ladder.
//!
//! `open` never fails: even a corrupt, huge, or unknown file yields a screen
//! the user can read or act on.

use std::sync::Arc;

use extract::{ExtractError, Section, SectionLabel};
use fmt_doc::RichDocument;
use fmt_pdf::{PdfDoc, PdfError};
use fmt_sheet::Workbook;
use guard::{GuardError, Limits};
use sniff::FileKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    Partial,
    Truncated,
    Rough,
    PlainTextPreview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoReason {
    TooLarge,
    TimedOut,
    FormatNotReady,
    Damaged,
    Unrecognized,
    Empty,
}

#[derive(Debug, Clone)]
pub enum DocumentView {
    RichDoc {
        doc: RichDocument,
        banner: Option<BannerKind>,
    },
    Spreadsheet {
        workbook: Workbook,
        banner: Option<BannerKind>,
    },
    Pdf {
        doc: PdfDoc,
    },
    Text {
        sections: Vec<Section>,
        banner: Option<BannerKind>,
    },
    Encrypted,
    Info {
        reason: InfoReason,
        looks_like_text: bool,
    },
}

#[derive(Debug, Clone)]
pub struct OpenDocument {
    pub name: String,
    pub size_bytes: u64,
    pub kind: FileKind,
    pub view: DocumentView,
    /// Kept so the user can still choose "Show as text" from the info screen.
    raw: Arc<Vec<u8>>,
}

impl OpenDocument {
    pub fn show_as_raw_text(&mut self, limits: &Limits) {
        let mut text = extract::decode_text(&self.raw);
        if text.chars().count() > limits.max_text_chars {
            text = text.chars().take(limits.max_text_chars).collect();
        }
        self.view = DocumentView::Text {
            sections: vec![Section::text_only(SectionLabel::None, text)],
            banner: Some(BannerKind::PlainTextPreview),
        };
    }

    pub fn outcome_tag(&self) -> &'static str {
        match &self.view {
            DocumentView::RichDoc { banner: None, .. }
            | DocumentView::Spreadsheet { banner: None, .. }
            | DocumentView::Pdf { .. }
            | DocumentView::Text { banner: None, .. } => "full",
            DocumentView::RichDoc {
                banner: Some(_), ..
            }
            | DocumentView::Spreadsheet {
                banner: Some(_), ..
            }
            | DocumentView::Text {
                banner: Some(_), ..
            } => "fallback_text",
            DocumentView::Encrypted => "encrypted",
            DocumentView::Info { .. } => "info",
        }
    }
}

pub fn open(name: String, bytes: Vec<u8>, limits: Limits) -> OpenDocument {
    let size_bytes = bytes.len() as u64;
    let raw = Arc::new(bytes);

    if size_bytes > limits.max_file_bytes {
        return OpenDocument {
            name,
            size_bytes,
            kind: FileKind::Unknown,
            view: DocumentView::Info {
                reason: InfoReason::TooLarge,
                looks_like_text: false,
            },
            raw,
        };
    }

    let raw_for_worker = Arc::clone(&raw);
    let name_for_worker = name.clone();
    let result = guard::run(limits.timeout, move || {
        let kind = sniff::detect(&raw_for_worker, Some(&name_for_worker));
        let view = build_view(kind, raw_for_worker, &limits);
        (kind, view)
    });

    match result {
        Ok((kind, view)) => OpenDocument {
            name,
            size_bytes,
            kind,
            view,
            raw,
        },
        Err(GuardError::TimedOut) => OpenDocument {
            name,
            size_bytes,
            kind: FileKind::Unknown,
            view: DocumentView::Info {
                reason: InfoReason::TimedOut,
                looks_like_text: false,
            },
            raw,
        },
        Err(GuardError::Panicked(msg)) => {
            log::error!("parser panic recovered for {name}: {msg}");
            OpenDocument {
                name,
                size_bytes,
                kind: FileKind::Unknown,
                view: DocumentView::Info {
                    reason: InfoReason::Damaged,
                    looks_like_text: false,
                },
                raw,
            }
        }
        Err(GuardError::Spawn(msg)) => {
            log::error!("worker spawn failed for {name}: {msg}");
            OpenDocument {
                name,
                size_bytes,
                kind: FileKind::Unknown,
                view: DocumentView::Info {
                    reason: InfoReason::Damaged,
                    looks_like_text: false,
                },
                raw,
            }
        }
    }
}

fn build_view(kind: FileKind, bytes: Arc<Vec<u8>>, limits: &Limits) -> DocumentView {
    if bytes.is_empty() {
        return DocumentView::Info {
            reason: InfoReason::Empty,
            looks_like_text: false,
        };
    }
    if kind == FileKind::EncryptedOffice {
        return DocumentView::Encrypted;
    }
    if kind == FileKind::Pdf {
        return match PdfDoc::open(bytes) {
            Ok(doc) => DocumentView::Pdf { doc },
            Err(PdfError::Encrypted) => DocumentView::Encrypted,
            Err(PdfError::Empty) => DocumentView::Info {
                reason: InfoReason::Empty,
                looks_like_text: false,
            },
            Err(PdfError::Invalid) => DocumentView::Info {
                reason: InfoReason::Damaged,
                looks_like_text: false,
            },
        };
    }
    if matches!(kind, FileKind::Docx | FileKind::Odt) {
        if let Ok(doc) = fmt_doc::parse(kind, &bytes, limits) {
            let banner = if doc.truncated {
                Some(BannerKind::Truncated)
            } else if doc.partial {
                Some(BannerKind::Partial)
            } else {
                None
            };
            return DocumentView::RichDoc { doc, banner };
        }
    }
    if matches!(
        kind,
        FileKind::Xlsx | FileKind::Xls | FileKind::Ods | FileKind::Csv
    ) {
        if let Ok(workbook) = fmt_sheet::parse(kind, &bytes, limits) {
            let banner = if workbook.truncated {
                Some(BannerKind::Truncated)
            } else if workbook.partial {
                Some(BannerKind::Partial)
            } else {
                None
            };
            return DocumentView::Spreadsheet { workbook, banner };
        }
    }
    if kind == FileKind::Unknown {
        return DocumentView::Info {
            reason: InfoReason::Unrecognized,
            looks_like_text: has_printable_text(&bytes),
        };
    }

    match extract::extract(kind, &bytes, limits) {
        Ok(extracted) if !extracted.is_empty() => {
            let banner = if extracted.rough {
                Some(BannerKind::Rough)
            } else if extracted.truncated {
                Some(BannerKind::Truncated)
            } else if extracted.partial {
                Some(BannerKind::Partial)
            } else if !matches!(kind, FileKind::Txt | FileKind::Csv) {
                Some(BannerKind::PlainTextPreview)
            } else {
                None
            };
            DocumentView::Text {
                sections: extracted.sections,
                banner,
            }
        }
        Ok(_) => DocumentView::Info {
            reason: InfoReason::Empty,
            looks_like_text: false,
        },
        Err(ExtractError::TooLarge) => DocumentView::Info {
            reason: InfoReason::TooLarge,
            looks_like_text: false,
        },
        Err(ExtractError::Unsupported) => DocumentView::Info {
            reason: InfoReason::FormatNotReady,
            looks_like_text: false,
        },
        Err(ExtractError::Container(_)) => DocumentView::Info {
            reason: InfoReason::Damaged,
            looks_like_text: has_printable_text(&bytes),
        },
    }
}

fn has_printable_text(bytes: &[u8]) -> bool {
    let head = bytes.get(..bytes.len().min(512)).unwrap_or(bytes);
    if head.is_empty() {
        return false;
    }
    let printable = head
        .iter()
        .filter(|&&b| matches!(b, 0x20..=0x7E | b'\n' | b'\r' | b'\t'))
        .count();
    printable * 100 / head.len() >= 70
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_plain_text() {
        let doc = open(
            "notes.txt".into(),
            b"Hello world".to_vec(),
            Limits::default(),
        );
        assert_eq!(doc.kind, FileKind::Txt);
        assert_eq!(doc.outcome_tag(), "full");
    }

    #[test]
    fn opens_csv_as_spreadsheet_grid() {
        let doc = open(
            "budget.csv".into(),
            b"Item,Qty\nPen,10\n".to_vec(),
            Limits::default(),
        );
        assert_eq!(doc.kind, FileKind::Csv);
        assert!(matches!(doc.view, DocumentView::Spreadsheet { .. }));
        assert_eq!(doc.outcome_tag(), "full");
    }

    #[test]
    fn opens_pdf_natively() {
        let pdf = b"%PDF-1.4\n\
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >> endobj\n\
xref\n0 4\n\
0000000000 65535 f \n\
0000000009 00000 n \n\
0000000058 00000 n \n\
0000000115 00000 n \n\
trailer << /Size 4 /Root 1 0 R >>\n\
startxref\n184\n%%EOF\n";
        let doc = open("page.pdf".into(), pdf.to_vec(), Limits::default());
        assert_eq!(doc.kind, FileKind::Pdf);
        assert!(matches!(doc.view, DocumentView::Pdf { .. }));
        assert_eq!(doc.outcome_tag(), "full");
    }

    #[test]
    fn binary_garbage_yields_info_screen_never_panics() {
        let doc = open(
            "mystery.bin".into(),
            vec![0, 1, 2, 3, 0, 255, 128, 0],
            Limits::default(),
        );
        assert_eq!(doc.outcome_tag(), "info");
    }

    #[test]
    fn oversized_file_rejected_before_parsing() {
        let limits = Limits {
            max_file_bytes: 4,
            ..Limits::default()
        };
        let doc = open("big.txt".into(), b"123456789".to_vec(), limits);
        assert!(matches!(
            doc.view,
            DocumentView::Info {
                reason: InfoReason::TooLarge,
                ..
            }
        ));
    }
}
