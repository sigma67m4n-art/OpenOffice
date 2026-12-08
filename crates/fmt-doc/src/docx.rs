//! Rich DOCX parser: reads `word/styles.xml`, `word/_rels/document.xml.rels`,
//! and `word/document.xml` into paragraphs, styled runs, lists, tables, page
//! breaks, and embedded images.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use guard::Limits;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::{
    local_name, parse_hex_rgb, Align, DocBlock, DocError, Paragraph, RichDocument, RunStyle, Table,
    TableCell, TableRow, TextRun,
};

const MAX_IMAGES: usize = 64;
const MAX_IMAGE_BYTES: usize = 12 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
struct StyleDef {
    heading: u8,
    align: Option<Align>,
    run: RunStyle,
}

pub fn parse(bytes: &[u8], limits: &Limits) -> Result<RichDocument, DocError> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| DocError::Container(e.to_string()))?;

    let mut inflated = 0u64;
    let styles = read_zip_part(&mut archive, "word/styles.xml", limits, &mut inflated)
        .ok()
        .flatten()
        .map(|xml| parse_styles(&xml))
        .unwrap_or_default();

    let rels = read_zip_part(
        &mut archive,
        "word/_rels/document.xml.rels",
        limits,
        &mut inflated,
    )
    .ok()
    .flatten()
    .map(|xml| parse_rels(&xml))
    .unwrap_or_default();

    let doc_xml = match read_zip_part(&mut archive, "word/document.xml", limits, &mut inflated)? {
        Some(data) => data,
        None => return Err(DocError::Container("missing word/document.xml".into())),
    };

    let mut blocks = Vec::new();
    let mut partial = false;
    let mut truncated = false;
    let mut chars_used = 0usize;
    let mut images_left = MAX_IMAGES;

    let mut reader = Reader::from_reader(doc_xml.as_slice());
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();

    // Parser state for nested body -> table -> row -> cell -> paragraph -> run.
    let mut in_body = false;
    let mut current_table: Option<Table> = None;
    let mut current_row: Option<TableRow> = None;
    let mut current_cell: Option<TableCell> = None;
    let mut in_tc_pr = false;

    let mut current_para: Option<Paragraph> = None;
    let mut in_p_pr = false;
    let mut in_num_pr = false;

    let mut in_run = false;
    let mut in_r_pr = false;
    let mut in_text = false;
    let mut run_style = RunStyle::default();
    let mut para_base_run = RunStyle::default();
    let mut run_text = String::new();
    let mut list_counters: HashMap<(String, u8), usize> = HashMap::new();
    let mut pending_num_id: Option<String> = None;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let qname = e.name();
                let lname = local_name(qname.as_ref());
                if lname == b"body" {
                    in_body = true;
                } else if !in_body {
                    continue;
                } else {
                    match lname {
                        b"tbl" if current_table.is_none() => {
                            current_table = Some(Table::default());
                        }
                        b"tr" if current_table.is_some() => {
                            current_row = Some(TableRow::default());
                        }
                        b"tc" if current_row.is_some() => {
                            current_cell = Some(TableCell {
                                col_span: 1,
                                ..TableCell::default()
                            });
                        }
                        b"tcPr" if current_cell.is_some() => {
                            in_tc_pr = true;
                        }
                        b"p" => {
                            current_para = Some(Paragraph {
                                space_after_pt: 6.0,
                                ..Paragraph::default()
                            });
                            para_base_run = RunStyle::default();
                            pending_num_id = None;
                        }
                        b"pPr" if current_para.is_some() => in_p_pr = true,
                        b"numPr" if in_p_pr => in_num_pr = true,
                        b"r" if current_para.is_some() => {
                            in_run = true;
                            run_style = para_base_run.clone();
                            run_text.clear();
                        }
                        b"rPr" if in_run => in_r_pr = true,
                        b"t" | b"delText" if in_run => in_text = true,
                        b"blip" | b"imagedata" => {
                            if let Some(img) = load_rel_image(
                                &e,
                                &rels,
                                &mut archive,
                                limits,
                                &mut inflated,
                                &mut images_left,
                            ) {
                                if current_table.is_none() {
                                    blocks.push(img);
                                }
                            }
                        }
                        _ => {
                            handle_props(
                                lname,
                                &e,
                                in_tc_pr,
                                in_p_pr,
                                in_num_pr,
                                in_r_pr,
                                &styles,
                                &mut current_row,
                                &mut current_cell,
                                &mut current_para,
                                &mut para_base_run,
                                &mut run_style,
                                &mut pending_num_id,
                            );
                        }
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                if !in_body {
                    continue;
                }
                let qname = e.name();
                let lname = local_name(qname.as_ref());
                match lname {
                    b"br" if in_run => {
                        let is_page = attr_val(&e, b"type").is_some_and(|v| v == "page");
                        if is_page && current_table.is_none() {
                            flush_run(&mut run_text, &run_style, &mut current_para);
                            if let Some(p) = current_para.take() {
                                if !p.is_empty() {
                                    blocks.push(DocBlock::Paragraph(p));
                                }
                            }
                            blocks.push(DocBlock::PageBreak);
                            current_para = Some(Paragraph {
                                space_after_pt: 6.0,
                                ..Paragraph::default()
                            });
                        } else {
                            push_chars(
                                &mut run_text,
                                "\n",
                                &mut chars_used,
                                limits.max_text_chars,
                                &mut truncated,
                            );
                        }
                    }
                    b"cr" if in_run => {
                        push_chars(
                            &mut run_text,
                            "\n",
                            &mut chars_used,
                            limits.max_text_chars,
                            &mut truncated,
                        );
                    }
                    b"tab" if in_run => {
                        push_chars(
                            &mut run_text,
                            "    ",
                            &mut chars_used,
                            limits.max_text_chars,
                            &mut truncated,
                        );
                    }
                    b"tblHeader" if current_row.is_some() => {
                        if let Some(row) = current_row.as_mut() {
                            row.is_header = true;
                        }
                    }
                    b"blip" | b"imagedata" => {
                        if let Some(img) = load_rel_image(
                            &e,
                            &rels,
                            &mut archive,
                            limits,
                            &mut inflated,
                            &mut images_left,
                        ) {
                            if current_table.is_none() {
                                blocks.push(img);
                            }
                        }
                    }
                    _ => {
                        handle_props(
                            lname,
                            &e,
                            in_tc_pr,
                            in_p_pr,
                            in_num_pr,
                            in_r_pr,
                            &styles,
                            &mut current_row,
                            &mut current_cell,
                            &mut current_para,
                            &mut para_base_run,
                            &mut run_style,
                            &mut pending_num_id,
                        );
                    }
                }
            }
            Ok(Event::Text(e)) if in_text => {
                if let Ok(t) = e.unescape() {
                    push_chars(
                        &mut run_text,
                        &t,
                        &mut chars_used,
                        limits.max_text_chars,
                        &mut truncated,
                    );
                }
            }
            Ok(Event::End(e)) => {
                let qname = e.name();
                let lname = local_name(qname.as_ref());
                match lname {
                    b"body" => in_body = false,
                    b"t" | b"delText" => in_text = false,
                    b"rPr" => in_r_pr = false,
                    b"r" => {
                        flush_run(&mut run_text, &run_style, &mut current_para);
                        in_run = false;
                        in_r_pr = false;
                        in_text = false;
                    }
                    b"numPr" => in_num_pr = false,
                    b"pPr" => {
                        in_p_pr = false;
                        if let (Some(num_id), Some(p)) =
                            (pending_num_id.take(), current_para.as_mut())
                        {
                            let lvl = p.indent_level;
                            let entry = list_counters.entry((num_id.clone(), lvl)).or_insert(0);
                            *entry += 1;
                            p.list_marker = Some(if lvl == 0 {
                                "•".to_owned()
                            } else {
                                "◦".to_owned()
                            });
                        }
                    }
                    b"p" => {
                        if let Some(p) = current_para.take() {
                            if let Some(cell) = current_cell.as_mut() {
                                if !p.is_empty() {
                                    cell.paragraphs.push(p);
                                }
                            } else if !p.is_empty() {
                                blocks.push(DocBlock::Paragraph(p));
                            }
                        }
                    }
                    b"tcPr" => in_tc_pr = false,
                    b"tc" => {
                        if let (Some(cell), Some(row)) = (current_cell.take(), current_row.as_mut())
                        {
                            row.cells.push(cell);
                        }
                    }
                    b"tr" => {
                        if let (Some(row), Some(tbl)) = (current_row.take(), current_table.as_mut())
                        {
                            let cols: usize = row.cells.iter().map(|c| c.col_span.max(1)).sum();
                            tbl.col_count = tbl.col_count.max(cols);
                            tbl.rows.push(row);
                        }
                    }
                    b"tbl" => {
                        if let Some(tbl) = current_table.take() {
                            if !tbl.rows.is_empty() {
                                blocks.push(DocBlock::Table(tbl));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => {
                partial = true;
                break;
            }
            _ => {}
        }
        if truncated {
            break;
        }
    }

    if blocks.is_empty() {
        return Err(DocError::Empty);
    }

    Ok(RichDocument {
        blocks,
        partial,
        truncated,
    })
}

#[allow(clippy::too_many_arguments)]
fn handle_props(
    lname: &[u8],
    e: &BytesStart<'_>,
    in_tc_pr: bool,
    in_p_pr: bool,
    in_num_pr: bool,
    in_r_pr: bool,
    styles: &HashMap<String, StyleDef>,
    current_row: &mut Option<TableRow>,
    current_cell: &mut Option<TableCell>,
    current_para: &mut Option<Paragraph>,
    para_base_run: &mut RunStyle,
    run_style: &mut RunStyle,
    pending_num_id: &mut Option<String>,
) {
    if in_tc_pr {
        if let Some(cell) = current_cell.as_mut() {
            match lname {
                b"gridSpan" => {
                    if let Some(n) = attr_val(e, b"val").and_then(|v| v.parse::<usize>().ok()) {
                        cell.col_span = n.clamp(1, 32);
                    }
                }
                b"shd" => {
                    if let Some(rgb) = attr_val(e, b"fill").and_then(|v| parse_hex_rgb(&v)) {
                        cell.shading = Some(rgb);
                    }
                }
                _ => {}
            }
        }
        return;
    }

    if lname == b"tblHeader" {
        if let Some(row) = current_row.as_mut() {
            row.is_header = true;
        }
        return;
    }

    if in_r_pr {
        apply_run_prop(lname, e, run_style);
        return;
    }

    if in_p_pr {
        if in_num_pr {
            match lname {
                b"ilvl" => {
                    if let Some(lvl) = attr_val(e, b"val").and_then(|v| v.parse::<u8>().ok()) {
                        if let Some(p) = current_para.as_mut() {
                            p.indent_level = lvl.min(6);
                        }
                    }
                }
                b"numId" => {
                    if let Some(id) = attr_val(e, b"val") {
                        if id != "0" {
                            *pending_num_id = Some(id);
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        if let Some(p) = current_para.as_mut() {
            match lname {
                b"pStyle" => {
                    if let Some(val) = attr_val(e, b"val") {
                        if let Some(def) = styles.get(&val) {
                            if def.heading > 0 {
                                p.heading = def.heading;
                            }
                            if let Some(a) = def.align {
                                p.align = a;
                            }
                            merge_run_style(para_base_run, &def.run);
                        } else if let Some(h) = infer_heading(&val) {
                            p.heading = h;
                            para_base_run.bold = true;
                        }
                    }
                }
                b"jc" => {
                    if let Some(val) = attr_val(e, b"val") {
                        p.align = match val.as_str() {
                            "center" => Align::Center,
                            "right" | "end" => Align::Right,
                            "both" | "distribute" => Align::Justify,
                            _ => Align::Left,
                        };
                    }
                }
                b"shd" => {
                    if let Some(rgb) = attr_val(e, b"fill").and_then(|v| parse_hex_rgb(&v)) {
                        p.shading = Some(rgb);
                    }
                }
                b"spacing" => {
                    if let Some(b) = attr_val(e, b"before").and_then(|v| v.parse::<f32>().ok()) {
                        p.space_before_pt = (b / 20.0).clamp(0.0, 36.0);
                    }
                    if let Some(a) = attr_val(e, b"after").and_then(|v| v.parse::<f32>().ok()) {
                        p.space_after_pt = (a / 20.0).clamp(0.0, 36.0);
                    }
                }
                _ => {}
            }
        }
    }
}

fn apply_run_prop(lname: &[u8], e: &BytesStart<'_>, style: &mut RunStyle) {
    let flag = |e: &BytesStart<'_>| -> bool {
        attr_val(e, b"val")
            .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("false") && v != "none")
    };
    match lname {
        b"b" | b"bCs" => style.bold = flag(e),
        b"i" | b"iCs" => style.italic = flag(e),
        b"u" => style.underline = flag(e),
        b"strike" | b"dstrike" => style.strike = flag(e),
        b"sz" => {
            if let Some(hp) = attr_val(e, b"val").and_then(|v| v.parse::<f32>().ok()) {
                style.size_pt = Some((hp / 2.0).clamp(7.0, 48.0));
            }
        }
        b"color" => {
            if let Some(rgb) = attr_val(e, b"val").and_then(|v| parse_hex_rgb(&v)) {
                style.color = Some(rgb);
            }
        }
        b"highlight" => {
            if let Some(val) = attr_val(e, b"val") {
                style.highlight = named_highlight(&val);
            }
        }
        b"shd" => {
            if let Some(rgb) = attr_val(e, b"fill").and_then(|v| parse_hex_rgb(&v)) {
                style.highlight = Some(rgb);
            }
        }
        _ => {}
    }
}

fn merge_run_style(dst: &mut RunStyle, src: &RunStyle) {
    if src.bold {
        dst.bold = true;
    }
    if src.italic {
        dst.italic = true;
    }
    if src.underline {
        dst.underline = true;
    }
    if src.strike {
        dst.strike = true;
    }
    if src.size_pt.is_some() {
        dst.size_pt = src.size_pt;
    }
    if src.color.is_some() {
        dst.color = src.color;
    }
}

fn named_highlight(name: &str) -> Option<[u8; 3]> {
    match name.to_ascii_lowercase().as_str() {
        "yellow" => Some([254, 240, 138]),
        "green" => Some([187, 247, 208]),
        "cyan" => Some([165, 243, 252]),
        "magenta" => Some([245, 208, 254]),
        "red" => Some([254, 202, 202]),
        "blue" => Some([191, 219, 254]),
        "lightgray" => Some([229, 231, 235]),
        _ => None,
    }
}

fn infer_heading(style_id: &str) -> Option<u8> {
    let lower = style_id.to_ascii_lowercase();
    if lower == "title" {
        return Some(1);
    }
    if lower == "subtitle" {
        return Some(2);
    }
    if let Some(rest) = lower.strip_prefix("heading") {
        let num = rest.trim().parse::<u8>().ok()?;
        if (1..=6).contains(&num) {
            return Some(num);
        }
    }
    None
}

fn parse_styles(xml: &[u8]) -> HashMap<String, StyleDef> {
    let mut map = HashMap::new();
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut cur_id: Option<String> = None;
    let mut cur_def = StyleDef::default();
    let mut in_r_pr = false;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let qname = e.name();
                let lname = local_name(qname.as_ref());
                match lname {
                    b"style" => {
                        cur_id = attr_val(&e, b"styleId");
                        cur_def = StyleDef::default();
                        if let Some(id) = cur_id.as_deref() {
                            if let Some(h) = infer_heading(id) {
                                cur_def.heading = h;
                            }
                        }
                    }
                    b"rPr" if cur_id.is_some() => in_r_pr = true,
                    _ if in_r_pr => apply_run_prop(lname, &e, &mut cur_def.run),
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                if cur_id.is_none() {
                    continue;
                }
                let qname = e.name();
                let lname = local_name(qname.as_ref());
                if in_r_pr {
                    apply_run_prop(lname, &e, &mut cur_def.run);
                } else if lname == b"name" {
                    if let Some(val) = attr_val(&e, b"val") {
                        if let Some(h) = infer_heading(&val) {
                            cur_def.heading = h;
                        }
                    }
                } else if lname == b"jc" {
                    if let Some(val) = attr_val(&e, b"val") {
                        cur_def.align = Some(match val.as_str() {
                            "center" => Align::Center,
                            "right" | "end" => Align::Right,
                            "both" => Align::Justify,
                            _ => Align::Left,
                        });
                    }
                }
            }
            Ok(Event::End(e)) => {
                let qname = e.name();
                match local_name(qname.as_ref()) {
                    b"rPr" => in_r_pr = false,
                    b"style" => {
                        if let Some(id) = cur_id.take() {
                            map.insert(id, std::mem::take(&mut cur_def));
                        }
                        in_r_pr = false;
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    map
}

fn parse_rels(xml: &[u8]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let qname = e.name();
                if local_name(qname.as_ref()) != b"Relationship" {
                    continue;
                }
                if let (Some(id), Some(target)) = (attr_val(&e, b"Id"), attr_val(&e, b"Target")) {
                    if !target.starts_with("http://") && !target.starts_with("https://") {
                        let path = if let Some(s) = target.strip_prefix('/') {
                            s.to_owned()
                        } else {
                            format!("word/{}", target.trim_start_matches("./"))
                        };
                        map.insert(id, path);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    map
}

fn load_rel_image(
    e: &BytesStart<'_>,
    rels: &HashMap<String, String>,
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    limits: &Limits,
    inflated: &mut u64,
    images_left: &mut usize,
) -> Option<DocBlock> {
    if *images_left == 0 {
        return None;
    }
    let rel_id = attr_val(e, b"embed").or_else(|| attr_val(e, b"id"))?;
    let path = rels.get(&rel_id)?;
    let bytes = read_zip_part(archive, path, limits, inflated)
        .ok()
        .flatten()?;
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    *images_left = images_left.saturating_sub(1);
    let name = path.rsplit('/').next().unwrap_or(path).to_owned();
    Some(DocBlock::Image { name, bytes })
}

fn read_zip_part(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    name: &str,
    limits: &Limits,
    inflated: &mut u64,
) -> Result<Option<Vec<u8>>, DocError> {
    let entry = match archive.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(DocError::Container(e.to_string())),
    };
    let budget = limits
        .max_part_bytes
        .min(limits.max_total_bytes.saturating_sub(*inflated));
    let mut out = Vec::new();
    let res = entry.take(budget.saturating_add(1)).read_to_end(&mut out);
    *inflated = inflated.saturating_add(out.len() as u64);
    if out.len() as u64 > budget {
        return Err(DocError::TooLarge);
    }
    match res {
        Ok(_) => Ok(Some(out)),
        Err(_) if !out.is_empty() => Ok(Some(out)),
        Err(e) => Err(DocError::Container(e.to_string())),
    }
}

fn attr_val(e: &BytesStart<'_>, wanted_local: &[u8]) -> Option<String> {
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()) == wanted_local {
            return String::from_utf8(attr.value.into_owned()).ok();
        }
    }
    None
}

fn flush_run(text: &mut String, style: &RunStyle, para: &mut Option<Paragraph>) {
    if text.is_empty() {
        return;
    }
    if let Some(p) = para.as_mut() {
        p.runs.push(TextRun {
            text: std::mem::take(text),
            style: style.clone(),
        });
    } else {
        text.clear();
    }
}

fn push_chars(dst: &mut String, src: &str, used: &mut usize, max: usize, truncated: &mut bool) {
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::Write;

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
    fn parses_headings_styled_runs_and_tables() {
        let bytes = make_zip(&[(
            "word/document.xml",
            br#"<w:document><w:body>
              <w:p><w:pPr><w:pStyle w:val="Heading1"/><w:jc w:val="center"/></w:pPr><w:r><w:t>Report</w:t></w:r></w:p>
              <w:p><w:r><w:rPr><w:b/><w:color w:val="1F5FBF"/></w:rPr><w:t>Summary</w:t></w:r></w:p>
              <w:tbl><w:tr><w:trPr><w:tblHeader/></w:trPr><w:tc><w:tcPr><w:shd w:fill="E5E7EB"/></w:tcPr><w:p><w:r><w:t>Col A</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            </w:body></w:document>"#,
        )]);
        let doc = parse(&bytes, &Limits::default()).unwrap();
        assert_eq!(doc.blocks.len(), 3);
        assert!(matches!(
            doc.blocks.first(),
            Some(DocBlock::Paragraph(p)) if p.heading == 1 && p.align == Align::Center
        ));
        assert!(matches!(
            doc.blocks.get(2),
            Some(DocBlock::Table(t)) if t.rows.len() == 1 && t.col_count == 1
        ));
    }
}
