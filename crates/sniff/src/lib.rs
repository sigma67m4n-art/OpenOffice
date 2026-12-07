//! Identifies a document's format from its bytes. The file name is only a
//! tie-breaker, because attachments often arrive with wrong or missing extensions.

use std::io::{Cursor, Read};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Docx,
    Xlsx,
    Pptx,
    Doc,
    Xls,
    Ppt,
    Odt,
    Ods,
    Odp,
    Rtf,
    Csv,
    Txt,
    Pdf,
    /// An OOXML file wrapped in ECMA-376 encryption (stored inside a CFB container).
    EncryptedOffice,
    Unknown,
}

/// Groups formats the way people think about them; drives the glyph color in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    Document,
    Spreadsheet,
    Presentation,
    Pdf,
    Text,
    Other,
}

impl FileKind {
    pub fn family(self) -> Family {
        match self {
            FileKind::Docx | FileKind::Doc | FileKind::Odt | FileKind::Rtf => Family::Document,
            FileKind::Xlsx | FileKind::Xls | FileKind::Ods | FileKind::Csv => Family::Spreadsheet,
            FileKind::Pptx | FileKind::Ppt | FileKind::Odp => Family::Presentation,
            FileKind::Pdf => Family::Pdf,
            FileKind::Txt => Family::Text,
            FileKind::EncryptedOffice | FileKind::Unknown => Family::Other,
        }
    }

    /// Short uppercase label shown in file metadata, e.g. "DOCX".
    pub fn label(self) -> &'static str {
        match self {
            FileKind::Docx => "DOCX",
            FileKind::Xlsx => "XLSX",
            FileKind::Pptx => "PPTX",
            FileKind::Doc => "DOC",
            FileKind::Xls => "XLS",
            FileKind::Ppt => "PPT",
            FileKind::Odt => "ODT",
            FileKind::Ods => "ODS",
            FileKind::Odp => "ODP",
            FileKind::Rtf => "RTF",
            FileKind::Csv => "CSV",
            FileKind::Txt => "TXT",
            FileKind::Pdf => "PDF",
            FileKind::EncryptedOffice => "Office",
            FileKind::Unknown => "File",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            FileKind::Docx => "docx",
            FileKind::Xlsx => "xlsx",
            FileKind::Pptx => "pptx",
            FileKind::Doc => "doc",
            FileKind::Xls => "xls",
            FileKind::Ppt => "ppt",
            FileKind::Odt => "odt",
            FileKind::Ods => "ods",
            FileKind::Odp => "odp",
            FileKind::Rtf => "rtf",
            FileKind::Csv => "csv",
            FileKind::Txt => "txt",
            FileKind::Pdf => "pdf",
            FileKind::EncryptedOffice => "encrypted",
            FileKind::Unknown => "unknown",
        }
    }

    pub fn from_str_lossy(s: &str) -> FileKind {
        ALL.iter()
            .copied()
            .find(|k| k.as_str() == s)
            .unwrap_or(FileKind::Unknown)
    }
}

const ALL: [FileKind; 15] = [
    FileKind::Docx,
    FileKind::Xlsx,
    FileKind::Pptx,
    FileKind::Doc,
    FileKind::Xls,
    FileKind::Ppt,
    FileKind::Odt,
    FileKind::Ods,
    FileKind::Odp,
    FileKind::Rtf,
    FileKind::Csv,
    FileKind::Txt,
    FileKind::Pdf,
    FileKind::EncryptedOffice,
    FileKind::Unknown,
];

const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ZIP_MAGIC: [u8; 4] = [b'P', b'K', 0x03, 0x04];
/// The ODF mimetype entry is a few dozen bytes; anything larger is not a real one.
const MAX_MIMETYPE_LEN: u64 = 256;

pub fn detect(bytes: &[u8], file_name: Option<&str>) -> FileKind {
    let ext = file_name.and_then(extension);

    if bytes.is_empty() {
        return ext.map(from_extension).unwrap_or(FileKind::Unknown);
    }
    // The PDF spec allows junk before the header; readers search the first 1 KB.
    let head = bytes.get(..bytes.len().min(1024)).unwrap_or(bytes);
    if find(head, b"%PDF-").is_some() {
        return FileKind::Pdf;
    }
    if bytes.starts_with(b"{\\rtf") {
        return FileKind::Rtf;
    }
    if bytes.starts_with(&CFB_MAGIC) {
        return detect_cfb(bytes).unwrap_or_else(|| {
            ext.map(from_extension)
                .filter(|k| matches!(k, FileKind::Doc | FileKind::Xls | FileKind::Ppt))
                .unwrap_or(FileKind::Unknown)
        });
    }
    if bytes.starts_with(&ZIP_MAGIC) {
        return detect_zip(bytes).unwrap_or_else(|| {
            // ODF files written without a mimetype entry: trust the extension.
            ext.map(from_extension)
                .filter(|k| matches!(k, FileKind::Odt | FileKind::Ods | FileKind::Odp))
                .unwrap_or(FileKind::Unknown)
        });
    }
    if looks_like_text(head) {
        return match ext.map(from_extension) {
            Some(FileKind::Csv) => FileKind::Csv,
            _ => FileKind::Txt,
        };
    }
    FileKind::Unknown
}

fn detect_cfb(bytes: &[u8]) -> Option<FileKind> {
    let cfb = cfb::CompoundFile::open(Cursor::new(bytes)).ok()?;
    let has = |name: &str| cfb.is_stream(name);
    if has("/EncryptionInfo") && has("/EncryptedPackage") {
        Some(FileKind::EncryptedOffice)
    } else if has("/WordDocument") {
        Some(FileKind::Doc)
    } else if has("/Workbook") || has("/Book") {
        Some(FileKind::Xls)
    } else if has("/PowerPoint Document") {
        Some(FileKind::Ppt)
    } else {
        None
    }
}

fn detect_zip(bytes: &[u8]) -> Option<FileKind> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;

    if let Ok(entry) = zip.by_name("mimetype") {
        let mut mime = String::new();
        if entry
            .take(MAX_MIMETYPE_LEN)
            .read_to_string(&mut mime)
            .is_ok()
        {
            let mime = mime.trim();
            // Templates (…text-template) are viewed the same way as documents.
            if mime.starts_with("application/vnd.oasis.opendocument.text") {
                return Some(FileKind::Odt);
            }
            if mime.starts_with("application/vnd.oasis.opendocument.spreadsheet") {
                return Some(FileKind::Ods);
            }
            if mime.starts_with("application/vnd.oasis.opendocument.presentation") {
                return Some(FileKind::Odp);
            }
        }
    }

    let names: Vec<&str> = zip.file_names().collect();
    let has = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
    if has("word/document.xml") {
        Some(FileKind::Docx)
    } else if has("xl/workbook.xml") {
        Some(FileKind::Xlsx)
    } else if has("ppt/presentation.xml") {
        Some(FileKind::Pptx)
    } else {
        None
    }
}

/// Rejects binary data: NUL bytes are never in text unless it is UTF-16 with a BOM.
fn looks_like_text(head: &[u8]) -> bool {
    if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    let controls = head
        .iter()
        .filter(|&&b| b < 0x09 || (0x0E..0x1B).contains(&b))
        .count();
    controls == 0 || controls * 100 / head.len().max(1) < 1
}

fn extension(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

fn from_extension(ext: String) -> FileKind {
    match ext.as_str() {
        "docx" | "docm" | "dotx" | "dotm" => FileKind::Docx,
        "xlsx" | "xlsm" | "xltx" | "xltm" => FileKind::Xlsx,
        "pptx" | "pptm" | "potx" | "ppsx" | "ppsm" => FileKind::Pptx,
        "doc" | "dot" => FileKind::Doc,
        "xls" | "xlt" => FileKind::Xls,
        "ppt" | "pps" | "pot" => FileKind::Ppt,
        "odt" | "ott" => FileKind::Odt,
        "ods" | "ots" => FileKind::Ods,
        "odp" | "otp" => FileKind::Odp,
        "rtf" => FileKind::Rtf,
        "csv" | "tsv" => FileKind::Csv,
        "txt" | "text" | "log" | "md" => FileKind::Txt,
        "pdf" => FileKind::Pdf,
        _ => FileKind::Unknown,
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for (name, data) in entries {
                w.start_file(*name, opts).unwrap();
                w.write_all(data).unwrap();
            }
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn detects_pdf_with_leading_junk() {
        assert_eq!(detect(b"\x00\x00junk%PDF-1.7\n", None), FileKind::Pdf);
    }

    #[test]
    fn detects_rtf_even_with_doc_extension() {
        assert_eq!(
            detect(b"{\\rtf1\\ansi hello}", Some("letter.doc")),
            FileKind::Rtf
        );
    }

    #[test]
    fn detects_ooxml_parts() {
        let docx = zip_with(&[
            ("[Content_Types].xml", b"<x/>"),
            ("word/document.xml", b"<x/>"),
        ]);
        assert_eq!(detect(&docx, Some("a.bin")), FileKind::Docx);
        let xlsx = zip_with(&[("xl/workbook.xml", b"<x/>")]);
        assert_eq!(detect(&xlsx, None), FileKind::Xlsx);
        let pptx = zip_with(&[("ppt/presentation.xml", b"<x/>")]);
        assert_eq!(detect(&pptx, None), FileKind::Pptx);
    }

    #[test]
    fn detects_odf_by_mimetype() {
        let odt = zip_with(&[("mimetype", b"application/vnd.oasis.opendocument.text")]);
        assert_eq!(detect(&odt, None), FileKind::Odt);
        let ods = zip_with(&[(
            "mimetype",
            b"application/vnd.oasis.opendocument.spreadsheet",
        )]);
        assert_eq!(detect(&ods, None), FileKind::Ods);
    }

    #[test]
    fn text_and_csv() {
        assert_eq!(detect(b"a,b\n1,2\n", Some("x.CSV")), FileKind::Csv);
        assert_eq!(detect(b"hello world", None), FileKind::Txt);
        assert_eq!(detect(&[0, 1, 2, 3, 4, 5, 0, 0], None), FileKind::Unknown);
    }

    #[test]
    fn truncated_containers_do_not_panic() {
        assert_eq!(detect(&CFB_MAGIC, Some("x.doc")), FileKind::Doc);
        assert_eq!(detect(&ZIP_MAGIC, None), FileKind::Unknown);
    }

    #[test]
    fn kind_round_trips_through_str() {
        for k in ALL {
            assert_eq!(FileKind::from_str_lossy(k.as_str()), k);
        }
    }
}
