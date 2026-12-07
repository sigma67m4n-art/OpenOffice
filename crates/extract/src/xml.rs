//! Tolerant XML text and embedded-image extraction for OOXML (DOCX, PPTX,
//! XLSX) and ODF (ODT, ODS, ODP).

use std::collections::HashMap;

use guard::Limits;
use quick_xml::events::Event;
use quick_xml::Reader;
use sniff::FileKind;

use crate::sink::{tidy, Sink};
use crate::zipread::{self, Zip};
use crate::{Block, ExtractError, Extracted, Section, SectionLabel};

const MAX_IMAGES_PER_DOC: usize = 48;
const MAX_IMAGE_BYTES: usize = 12 * 1024 * 1024;

pub fn docx(bytes: &[u8], limits: &Limits) -> Result<Extracted, ExtractError> {
    let mut zip = Zip::open(bytes, limits)?;
    let rels = read_rels(&mut zip, "word/_rels/document.xml.rels", "word/");

    let xml = match zip.read("word/document.xml")? {
        Some(data) => data,
        None => return Err(ExtractError::Container("missing word/document.xml".into())),
    };

    let mut images_left = MAX_IMAGES_PER_DOC;
    let (blocks, plain, partial, truncated) = walk_ooxml_blocks(
        &xml,
        &rels,
        &mut zip,
        limits.max_text_chars,
        &mut images_left,
    );

    Ok(Extracted {
        sections: vec![Section {
            label: SectionLabel::None,
            text: plain,
            blocks,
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
    let mut images_left = MAX_IMAGES_PER_DOC;

    for (num, path) in slides {
        if remaining == 0 {
            truncated = true;
            break;
        }
        let rels_path = format!("ppt/slides/_rels/slide{num}.xml.rels");
        let rels = read_rels(&mut zip, &rels_path, "ppt/slides/");
        match zip.read(&path) {
            Ok(Some(xml)) => {
                let (blocks, plain, p, t) =
                    walk_ooxml_blocks(&xml, &rels, &mut zip, remaining, &mut images_left);
                partial |= p;
                truncated |= t;
                remaining = remaining.saturating_sub(plain.chars().count());
                sections.push(Section {
                    label: SectionLabel::Slide(num),
                    text: plain,
                    blocks,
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
                sections.push(Section::text_only(SectionLabel::Sheet(num), text));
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

    let mut images_left = MAX_IMAGES_PER_DOC;
    let (blocks, plain, ok, truncated) = walk_odf_blocks(
        &xml,
        kind,
        &mut zip,
        limits.max_text_chars,
        &mut images_left,
    );

    Ok(Extracted {
        sections: vec![Section {
            label: SectionLabel::None,
            text: plain,
            blocks,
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

/// Parses an OOXML `.rels` file mapping `Id` -> normalized zip path (e.g. `word/media/image1.png`).
fn read_rels(zip: &mut Zip<'_>, rels_path: &str, base_dir: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(Some(xml)) = zip.read(rels_path) else {
        return map;
    };
    let mut reader = Reader::from_reader(xml.as_slice());
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let qname = e.name();
                if local_name(qname.as_ref()) != b"Relationship" {
                    continue;
                }
                let mut id = None;
                let mut target = None;
                for attr in e.attributes().flatten() {
                    match attr.key.as_ref() {
                        b"Id" => id = String::from_utf8(attr.value.into_owned()).ok(),
                        b"Target" => target = String::from_utf8(attr.value.into_owned()).ok(),
                        _ => {}
                    }
                }
                if let (Some(id), Some(target)) = (id, target) {
                    if !target.starts_with("http://") && !target.starts_with("https://") {
                        map.insert(id, resolve_zip_path(base_dir, &target));
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    map
}

fn resolve_zip_path(base_dir: &str, target: &str) -> String {
    if let Some(stripped) = target.strip_prefix('/') {
        return stripped.to_owned();
    }
    let mut parts: Vec<&str> = base_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn walk_ooxml_blocks(
    xml: &[u8],
    rels: &HashMap<String, String>,
    zip: &mut Zip<'_>,
    max_chars: usize,
    images_left: &mut usize,
) -> (Vec<Block>, String, bool, bool) {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut in_text = false;
    let mut partial = false;
    let mut truncated = false;
    let mut chars_used = 0usize;
    let mut current_text = String::new();
    let mut plain_all = String::new();
    let mut blocks = Vec::new();

    let flush_text = |current: &mut String, plain: &mut String, out: &mut Vec<Block>| {
        let cleaned = tidy(current);
        if !cleaned.is_empty() {
            if !plain.is_empty() {
                plain.push('\n');
            }
            plain.push_str(&cleaned);
            out.push(Block::Text(cleaned));
        }
        current.clear();
    };

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let qname = e.name();
                let lname = local_name(qname.as_ref());
                if lname == b"t" {
                    in_text = true;
                } else if lname == b"blip" || lname == b"imagedata" {
                    maybe_emit_rel_image(
                        &e,
                        rels,
                        zip,
                        images_left,
                        &mut current_text,
                        &mut plain_all,
                        &mut blocks,
                    );
                }
            }
            Ok(Event::Empty(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"br" | b"cr" => push_bounded(
                        &mut current_text,
                        "\n",
                        &mut chars_used,
                        max_chars,
                        &mut truncated,
                    ),
                    b"tab" => push_bounded(
                        &mut current_text,
                        "\t",
                        &mut chars_used,
                        max_chars,
                        &mut truncated,
                    ),
                    b"blip" | b"imagedata" => {
                        maybe_emit_rel_image(
                            &e,
                            rels,
                            zip,
                            images_left,
                            &mut current_text,
                            &mut plain_all,
                            &mut blocks,
                        );
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"t" => in_text = false,
                    b"p" | b"tr" => {
                        push_bounded(
                            &mut current_text,
                            "\n",
                            &mut chars_used,
                            max_chars,
                            &mut truncated,
                        );
                    }
                    b"tc" => {
                        push_bounded(
                            &mut current_text,
                            "\t",
                            &mut chars_used,
                            max_chars,
                            &mut truncated,
                        );
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(e)) if in_text => {
                if let Ok(text) = e.unescape() {
                    push_bounded(
                        &mut current_text,
                        &text,
                        &mut chars_used,
                        max_chars,
                        &mut truncated,
                    );
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => {
                partial = true;
                break;
            }
            _ => {}
        }
        if truncated && *images_left == 0 {
            break;
        }
    }

    flush_text(&mut current_text, &mut plain_all, &mut blocks);
    (blocks, plain_all, partial, truncated)
}

fn maybe_emit_rel_image(
    e: &quick_xml::events::BytesStart<'_>,
    rels: &HashMap<String, String>,
    zip: &mut Zip<'_>,
    images_left: &mut usize,
    current_text: &mut String,
    plain_all: &mut String,
    blocks: &mut Vec<Block>,
) {
    if *images_left == 0 {
        return;
    }
    let mut rel_id = None;
    for attr in e.attributes().flatten() {
        let key = local_name(attr.key.as_ref());
        if key == b"embed" || key == b"id" {
            rel_id = String::from_utf8(attr.value.into_owned()).ok();
            break;
        }
    }
    let Some(id) = rel_id else { return };
    let Some(path) = rels.get(&id) else { return };
    let Ok(Some(bytes)) = zip.read(path) else {
        return;
    };
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return;
    }

    let cleaned = tidy(current_text);
    if !cleaned.is_empty() {
        if !plain_all.is_empty() {
            plain_all.push('\n');
        }
        plain_all.push_str(&cleaned);
        blocks.push(Block::Text(cleaned));
    }
    current_text.clear();

    let name = path.rsplit('/').next().unwrap_or(path).to_owned();
    blocks.push(Block::Image { name, bytes });
    *images_left = images_left.saturating_sub(1);
}

fn push_bounded(dst: &mut String, src: &str, used: &mut usize, max: usize, truncated: &mut bool) {
    if *truncated {
        return;
    }
    for c in src.chars() {
        if *used >= max {
            *truncated = true;
            return;
        }
        dst.push(c);
        *used += 1;
    }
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
            Ok(Event::Start(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"si" => {
                        in_si = true;
                        current.clear();
                    }
                    b"t" if in_si => in_t = true,
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"t" => in_t = false,
                    b"si" => {
                        in_si = false;
                        out.push(std::mem::take(&mut current));
                    }
                    _ => {}
                }
            }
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
            Ok(Event::Start(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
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
                }
            }
            Ok(Event::End(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"v" | b"t" => in_value = false,
                    b"row" => sink.push_char('\n'),
                    _ => {}
                }
            }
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

fn walk_odf_blocks(
    xml: &[u8],
    kind: FileKind,
    zip: &mut Zip<'_>,
    max_chars: usize,
    images_left: &mut usize,
) -> (Vec<Block>, String, bool, bool) {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut in_para = false;
    let mut ok = true;
    let mut truncated = false;
    let mut chars_used = 0usize;
    let mut current_text = String::new();
    let mut plain_all = String::new();
    let mut blocks = Vec::new();

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"p" | b"h" => in_para = true,
                    b"image" => maybe_emit_odf_image(
                        &e,
                        zip,
                        images_left,
                        &mut current_text,
                        &mut plain_all,
                        &mut blocks,
                    ),
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"s" => push_bounded(
                        &mut current_text,
                        " ",
                        &mut chars_used,
                        max_chars,
                        &mut truncated,
                    ),
                    b"tab" => push_bounded(
                        &mut current_text,
                        "\t",
                        &mut chars_used,
                        max_chars,
                        &mut truncated,
                    ),
                    b"line-break" => push_bounded(
                        &mut current_text,
                        "\n",
                        &mut chars_used,
                        max_chars,
                        &mut truncated,
                    ),
                    b"image" => maybe_emit_odf_image(
                        &e,
                        zip,
                        images_left,
                        &mut current_text,
                        &mut plain_all,
                        &mut blocks,
                    ),
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"p" | b"h" => {
                        in_para = false;
                        let sep = if kind == FileKind::Ods { "\t" } else { "\n" };
                        push_bounded(
                            &mut current_text,
                            sep,
                            &mut chars_used,
                            max_chars,
                            &mut truncated,
                        );
                    }
                    b"table-row" => {
                        push_bounded(
                            &mut current_text,
                            "\n",
                            &mut chars_used,
                            max_chars,
                            &mut truncated,
                        );
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(e)) if in_para => {
                if let Ok(text) = e.unescape() {
                    push_bounded(
                        &mut current_text,
                        &text,
                        &mut chars_used,
                        max_chars,
                        &mut truncated,
                    );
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

    let cleaned = tidy(&current_text);
    if !cleaned.is_empty() {
        if !plain_all.is_empty() {
            plain_all.push('\n');
        }
        plain_all.push_str(&cleaned);
        blocks.push(Block::Text(cleaned));
    }
    (blocks, plain_all, ok, truncated)
}

fn maybe_emit_odf_image(
    e: &quick_xml::events::BytesStart<'_>,
    zip: &mut Zip<'_>,
    images_left: &mut usize,
    current_text: &mut String,
    plain_all: &mut String,
    blocks: &mut Vec<Block>,
) {
    if *images_left == 0 {
        return;
    }
    let mut href = None;
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()) == b"href" {
            href = String::from_utf8(attr.value.into_owned()).ok();
            break;
        }
    }
    let Some(path) = href else { return };
    let normalized = path.trim_start_matches("./");
    let Ok(Some(bytes)) = zip.read(normalized) else {
        return;
    };
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return;
    }

    let cleaned = tidy(current_text);
    if !cleaned.is_empty() {
        if !plain_all.is_empty() {
            plain_all.push('\n');
        }
        plain_all.push_str(&cleaned);
        blocks.push(Block::Text(cleaned));
    }
    current_text.clear();

    let name = normalized
        .rsplit('/')
        .next()
        .unwrap_or(normalized)
        .to_owned();
    blocks.push(Block::Image { name, bytes });
    *images_left = images_left.saturating_sub(1);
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
    fn extracts_docx_paragraphs_and_embedded_image() {
        let bytes = make_zip(&[
            (
                "word/_rels/document.xml.rels",
                br#"<Relationships><Relationship Id="rId5" Target="media/photo.png"/></Relationships>"#,
            ),
            ("word/media/photo.png", b"\x89PNG\r\n\x1a\nfake"),
            (
                "word/document.xml",
                br#"<w:document><w:body><w:p><w:r><w:t>Hello &amp; welcome</w:t></w:r></w:p><w:p><w:r><w:drawing><a:blip r:embed="rId5"/></w:drawing></w:r></w:p><w:p><w:r><w:t>Second line</w:t></w:r></w:p></w:body></w:document>"#,
            ),
        ]);
        let out = docx(&bytes, &Limits::default()).unwrap();
        let sec = out.sections.first().unwrap();
        assert_eq!(sec.text, "Hello & welcome\nSecond line");
        assert_eq!(sec.blocks.len(), 3);
        assert!(
            matches!(sec.blocks.get(1), Some(Block::Image { name, .. }) if name == "photo.png")
        );
        assert!(!out.partial);
    }

    #[test]
    fn extracts_xlsx_with_shared_strings() {
        let bytes = make_zip(&[
            (
                "xl/sharedStrings.xml",
                br#"<sst><si><t>Item</t></si><si><t>Qty</t></si></sst>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                br#"<worksheet><sheetData><row><c t="s"><v>0</v></c><c t="s"><v>1</v></c></row><row><c><v>42</v></c></row></sheetData></worksheet>"#,
            ),
        ]);
        let out = xlsx(&bytes, &Limits::default()).unwrap();
        assert_eq!(out.sections.first().unwrap().text, "Item\tQty\n42");
    }
}
