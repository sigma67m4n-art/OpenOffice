//! Tolerant XML text extraction for OOXML (DOCX, PPTX, XLSX) and ODF (ODT, ODS, ODP).

use guard::Limits;
use quick_xml::events::Event;
use quick_xml::Reader;
use sniff::FileKind;

use crate::sink::Sink;
use crate::zipread::{self, Zip};
use crate::{ExtractError, Extracted, Section, SectionLabel};

pub fn docx(bytes: &[u8], limits: &Limits) -> Result<Extracted, ExtractError> {
    let mut zip = Zip::open(bytes, limits)?;
    let mut sink = Sink::new(limits.max_text_chars);
    let mut partial = false;

    match zip.read("word/document.xml") {
        Ok(Some(xml)) => {
            if !walk_ooxml_text(&xml, &mut sink) {
                partial = true;
            }
        }
        Ok(None) => return Err(ExtractError::Container("missing word/document.xml".into())),
        Err(e) => return Err(e),
    }

    let truncated = sink.truncated();
    Ok(Extracted {
        sections: vec![Section {
            label: SectionLabel::None,
            text: sink.finish(),
        }],
        partial,
        truncated,
        rough: false,
    })
}

pub fn pptx(bytes: &[u8], limits: &Limits) -> Result<Extracted, ExtractError> {
    let mut zip = Zip::open(bytes, limits)?;
    let names = zip.names();
    let slides = zipread::numbered(&names, "ppt/slides/slide", ".xml");
    if slides.is_empty() {
        return Err(ExtractError::Container("no slides found".into()));
    }

    let mut sections = Vec::with_capacity(slides.len());
    let mut partial = false;
    let mut truncated = false;
    let mut remaining = limits.max_text_chars;

    for (num, path) in slides {
        if remaining == 0 {
            truncated = true;
            break;
        }
        match zip.read(&path) {
            Ok(Some(xml)) => {
                let mut sink = Sink::new(remaining);
                if !walk_ooxml_text(&xml, &mut sink) {
                    partial = true;
                }
                if sink.truncated() {
                    truncated = true;
                }
                let text = sink.finish();
                remaining = remaining.saturating_sub(text.chars().count());
                sections.push(Section {
                    label: SectionLabel::Slide(num),
                    text,
                });
            }
            Ok(None) => partial = true,
            Err(ExtractError::TooLarge) => return Err(ExtractError::TooLarge),
            Err(_) => partial = true,
        }
    }

    Ok(Extracted {
        sections,
        partial,
        truncated,
        rough: false,
    })
}

pub fn xlsx(bytes: &[u8], limits: &Limits) -> Result<Extracted, ExtractError> {
    let mut zip = Zip::open(bytes, limits)?;
    let shared = match zip.read("xl/sharedStrings.xml") {
        Ok(Some(xml)) => parse_shared_strings(&xml),
        Ok(None) => Vec::new(),
        Err(ExtractError::TooLarge) => return Err(ExtractError::TooLarge),
        Err(_) => Vec::new(),
    };

    let names = zip.names();
    let sheets = zipread::numbered(&names, "xl/worksheets/sheet", ".xml");
    if sheets.is_empty() {
        return Err(ExtractError::Container("no worksheets found".into()));
    }

    let mut sections = Vec::with_capacity(sheets.len());
    let mut partial = false;
    let mut truncated = false;
    let mut remaining = limits.max_text_chars;

    for (num, path) in sheets {
        if remaining == 0 {
            truncated = true;
            break;
        }
        match zip.read(&path) {
            Ok(Some(xml)) => {
                let mut sink = Sink::new(remaining);
                if !walk_xlsx_sheet(&xml, &shared, &mut sink) {
                    partial = true;
                }
                if sink.truncated() {
                    truncated = true;
                }
                let text = sink.finish();
                remaining = remaining.saturating_sub(text.chars().count());
                sections.push(Section {
                    label: SectionLabel::Sheet(num),
                    text,
                });
            }
            Ok(None) => partial = true,
            Err(ExtractError::TooLarge) => return Err(ExtractError::TooLarge),
            Err(_) => partial = true,
        }
    }

    Ok(Extracted {
        sections,
        partial,
        truncated,
        rough: false,
    })
}

pub fn odf(kind: FileKind, bytes: &[u8], limits: &Limits) -> Result<Extracted, ExtractError> {
    let mut zip = Zip::open(bytes, limits)?;
    let xml = match zip.read("content.xml")? {
        Some(data) => data,
        None => return Err(ExtractError::Container("missing content.xml".into())),
    };

    let mut sink = Sink::new(limits.max_text_chars);
    let ok = walk_odf_text(&xml, kind, &mut sink);
    let truncated = sink.truncated();
    Ok(Extracted {
        sections: vec![Section {
            label: SectionLabel::None,
            text: sink.finish(),
        }],
        partial: !ok,
        truncated,
        rough: false,
    })
}

fn local_name(bytes: &[u8]) -> &[u8] {
    match bytes.iter().rposition(|&b| b == b':') {
        Some(pos) => bytes.get(pos + 1..).unwrap_or(bytes),
        None => bytes,
    }
}

fn walk_ooxml_text(xml: &[u8], sink: &mut Sink) -> bool {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut in_text = false;
    let mut ok = true;

    while !sink.is_full() {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let qname = e.name();
                if local_name(qname.as_ref()) == b"t" {
                    in_text = true;
                }
            }
            Ok(Event::Empty(e)) => match local_name(e.name().as_ref()) {
                b"br" | b"cr" => sink.push_char('\n'),
                b"tab" => sink.push_char('\t'),
                _ => {}
            },
            Ok(Event::End(e)) => match local_name(e.name().as_ref()) {
                b"t" => in_text = false,
                b"p" | b"tr" => sink.push_char('\n'),
                b"tc" => sink.push_char('\t'),
                _ => {}
            },
            Ok(Event::Text(e)) if in_text => {
                if let Ok(text) = e.unescape() {
                    sink.push(&text);
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => {
                ok = false;
                break;
            }
            _ => {}
        }
    }
    ok
}

fn parse_shared_strings(xml: &[u8]) -> Vec<String> {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_si = false;
    let mut in_t = false;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match local_name(e.name().as_ref()) {
                b"si" => {
                    in_si = true;
                    current.clear();
                }
                b"t" if in_si => in_t = true,
                _ => {}
            },
            Ok(Event::End(e)) => match local_name(e.name().as_ref()) {
                b"t" => in_t = false,
                b"si" => {
                    in_si = false;
                    out.push(std::mem::take(&mut current));
                }
                _ => {}
            },
            Ok(Event::Text(e)) if in_t => {
                if let Ok(text) = e.unescape() {
                    current.push_str(&text);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn walk_xlsx_sheet(xml: &[u8], shared: &[String], sink: &mut Sink) -> bool {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut cell_is_shared = false;
    let mut in_value = false;
    let mut first_in_row = true;
    let mut ok = true;

    while !sink.is_full() {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match local_name(e.name().as_ref()) {
                b"row" => first_in_row = true,
                b"c" => {
                    cell_is_shared = false;
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"t" && attr.value.as_ref() == b"s" {
                            cell_is_shared = true;
                        }
                    }
                }
                b"v" | b"t" => in_value = true,
                _ => {}
            },
            Ok(Event::End(e)) => match local_name(e.name().as_ref()) {
                b"v" | b"t" => in_value = false,
                b"row" => sink.push_char('\n'),
                _ => {}
            },
            Ok(Event::Text(e)) if in_value => {
                if let Ok(raw) = e.unescape() {
                    if !first_in_row {
                        sink.push_char('\t');
                    }
                    first_in_row = false;
                    if cell_is_shared {
                        if let Ok(idx) = raw.trim().parse::<usize>() {
                            if let Some(s) = shared.get(idx) {
                                sink.push(s);
                            }
                        }
                    } else {
                        sink.push(&raw);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => {
                ok = false;
                break;
            }
            _ => {}
        }
    }
    ok
}

fn walk_odf_text(xml: &[u8], kind: FileKind, sink: &mut Sink) -> bool {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut in_para = false;
    let mut ok = true;

    while !sink.is_full() {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match local_name(e.name().as_ref()) {
                b"p" | b"h" => in_para = true,
                _ => {}
            },
            Ok(Event::Empty(e)) => match local_name(e.name().as_ref()) {
                b"s" => sink.push_char(' '),
                b"tab" => sink.push_char('\t'),
                b"line-break" => sink.push_char('\n'),
                _ => {}
            },
            Ok(Event::End(e)) => match local_name(e.name().as_ref()) {
                b"p" | b"h" => {
                    in_para = false;
                    let sep = if kind == FileKind::Ods { '\t' } else { '\n' };
                    sink.push_char(sep);
                }
                b"table-row" => sink.push_char('\n'),
                _ => {}
            },
            Ok(Event::Text(e)) if in_para => {
                if let Ok(text) = e.unescape() {
                    sink.push(&text);
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => {
                ok = false;
                break;
            }
            _ => {}
        }
    }
    ok
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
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
    fn extracts_docx_paragraphs() {
        let bytes = make_zip(&[(
            "word/document.xml",
            br#"<w:document><w:body><w:p><w:r><w:t>Hello &amp; welcome</w:t></w:r></w:p><w:p><w:r><w:t>Second line</w:t></w:r></w:p></w:body></w:document>"#,
        )]);
        let out = docx(&bytes, &Limits::default()).unwrap();
        assert_eq!(
            out.sections.first().unwrap().text,
            "Hello & welcome\nSecond line"
        );
        assert!(!out.partial);
    }

    #[test]
    fn extracts_xlsx_with_shared_strings() {
        let bytes = make_zip(&[
            ("xl/sharedStrings.xml", br#"<sst><si><t>Item</t></si><si><t>Qty</t></si></sst>"#),
            (
                "xl/worksheets/sheet1.xml",
                br#"<worksheet><sheetData><row><c t="s"><v>0</v></c><c t="s"><v>1</v></c></row><row><c><v>42</v></c></row></sheetData></worksheet>"#,
            ),
        ]);
        let out = xlsx(&bytes, &Limits::default()).unwrap();
        assert_eq!(out.sections.first().unwrap().text, "Item\tQty\n42");
    }
}
