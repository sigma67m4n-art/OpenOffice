//! Extracts ECMA-376 SpreadsheetML visual metadata: workbook sheet-to-path
//! resolution (`xl/workbook.xml` + `xl/_rels/workbook.xml.rels`), theme colors,
//! number formats, fonts, fills, 4-edge borders, alignments (`wrapText`), column
//! widths, row heights, freeze panes, gridlines, and merged cell ranges.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::{
    biff8_indexed_color, BorderEdge, BorderStyle, CellAlign, CellBorders, CellStyle, CellVAlign,
    MergedRange, SheetExtras,
};

const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;

/// Default Office theme palette (indices 0..=11: lt1, dk1, lt2, dk2, accent1..6, hlink, folHlink).
const OFFICE_THEME: [[u8; 3]; 12] = [
    [255, 255, 255], // 0: lt1
    [0, 0, 0],       // 1: dk1
    [231, 230, 230], // 2: lt2
    [68, 84, 106],   // 3: dk2
    [68, 114, 196],  // 4: accent1
    [237, 125, 49],  // 5: accent2
    [165, 165, 165], // 6: accent3
    [255, 192, 0],   // 7: accent4
    [91, 155, 213],  // 8: accent5
    [112, 173, 71],  // 9: accent6
    [5, 99, 193],    // 10: hlink
    [149, 79, 114],  // 11: folHlink
];

#[derive(Clone, Default)]
struct FontDef {
    bold: bool,
    italic: bool,
    size_pt: Option<f32>,
    color: Option<[u8; 3]>,
}

pub(crate) fn extract_xlsx_extras(bytes: &[u8]) -> HashMap<String, SheetExtras> {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return HashMap::new();
    };

    let theme = read_part(&mut archive, "xl/theme/theme1.xml")
        .map(|xml| parse_theme(&xml))
        .unwrap_or(OFFICE_THEME);

    let xfs = read_part(&mut archive, "xl/styles.xml")
        .map(|xml| parse_styles(&xml, &theme))
        .unwrap_or_default();

    let rels = read_part(&mut archive, "xl/_rels/workbook.xml.rels")
        .map(|xml| parse_wb_rels(&xml))
        .unwrap_or_default();

    let sheets = read_part(&mut archive, "xl/workbook.xml")
        .map(|xml| parse_workbook_sheets(&xml))
        .unwrap_or_default();

    let mut out = HashMap::new();
    for (name, rid) in sheets {
        let Some(path) = rels.get(&rid) else {
            continue;
        };
        if let Some(xml) = read_part(&mut archive, path) {
            out.insert(name, parse_sheet_extras(&xml, &xfs));
        }
    }
    out
}

fn read_part(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let entry = archive.by_name(name).ok()?;
    let mut out = Vec::new();
    entry.take(MAX_XML_BYTES).read_to_end(&mut out).ok()?;
    Some(out)
}

fn parse_theme(xml: &[u8]) -> [[u8; 3]; 12] {
    let mut palette = OFFICE_THEME;
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut in_scheme = false;
    let mut slot_idx: Option<usize> = None;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let q = e.name();
                let l = local(q.as_ref());
                if l == b"clrScheme" {
                    in_scheme = true;
                } else if in_scheme && slot_idx.is_none() {
                    slot_idx = theme_slot_index(l);
                } else if let Some(idx) = slot_idx {
                    let hex = match l {
                        b"srgbClr" => attr(&e, b"val"),
                        b"sysClr" => attr(&e, b"lastClr").or_else(|| attr(&e, b"val")),
                        _ => None,
                    };
                    if let (Some(rgb), Some(dst)) =
                        (hex.as_deref().and_then(parse_hex_rgb), palette.get_mut(idx))
                    {
                        *dst = rgb;
                    }
                }
            }
            Ok(Event::End(e)) => {
                let q = e.name();
                let l = local(q.as_ref());
                if l == b"clrScheme" {
                    in_scheme = false;
                    slot_idx = None;
                } else if in_scheme && theme_slot_index(l).is_some() {
                    slot_idx = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    palette
}

fn theme_slot_index(tag: &[u8]) -> Option<usize> {
    match tag {
        b"lt1" => Some(0),
        b"dk1" => Some(1),
        b"lt2" => Some(2),
        b"dk2" => Some(3),
        b"accent1" => Some(4),
        b"accent2" => Some(5),
        b"accent3" => Some(6),
        b"accent4" => Some(7),
        b"accent5" => Some(8),
        b"accent6" => Some(9),
        b"hlink" => Some(10),
        b"folHlink" => Some(11),
        _ => None,
    }
}

fn parse_wb_rels(xml: &[u8]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let q = e.name();
                if local(q.as_ref()) != b"Relationship" {
                    continue;
                }
                if let (Some(id), Some(target)) = (attr(&e, b"Id"), attr(&e, b"Target")) {
                    let clean = target.trim_start_matches("./");
                    let full = if let Some(s) = clean.strip_prefix('/') {
                        s.to_owned()
                    } else if clean.starts_with("xl/") {
                        clean.to_owned()
                    } else {
                        format!("xl/{clean}")
                    };
                    map.insert(id, full);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    map
}

fn parse_workbook_sheets(xml: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let q = e.name();
                if local(q.as_ref()) != b"sheet" {
                    continue;
                }
                if let (Some(name), Some(rid)) = (attr(&e, b"name"), attr(&e, b"id")) {
                    out.push((name, rid));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn parse_styles(xml: &[u8], theme: &[[u8; 3]; 12]) -> Vec<CellStyle> {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();

    let mut num_fmts: HashMap<u32, String> = HashMap::new();
    let mut fonts: Vec<FontDef> = Vec::new();
    let mut fills: Vec<Option<[u8; 3]>> = Vec::new();
    let mut borders: Vec<CellBorders> = Vec::new();
    let mut xfs: Vec<CellStyle> = Vec::new();

    let mut section = 0u8; // 1=fonts, 2=fills, 3=borders, 4=cellXfs, 5=numFmts
    let mut cur_font: Option<FontDef> = None;
    let mut in_fill = false;
    let mut cur_fill_solid = false;
    let mut cur_fill_fg: Option<[u8; 3]> = None;
    let mut cur_fill_bg: Option<[u8; 3]> = None;
    let mut cur_border: Option<CellBorders> = None;
    let mut cur_edge: Option<u8> = None; // 0=left,1=right,2=top,3=bottom
    let mut cur_xf: Option<CellStyle> = None;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let q = e.name();
                let l = local(q.as_ref());
                match l {
                    b"numFmts" => section = 5,
                    b"fonts" => section = 1,
                    b"fills" => section = 2,
                    b"borders" => section = 3,
                    b"cellXfs" => section = 4,
                    b"numFmt" if section == 5 => {
                        if let (Some(id), Some(code)) = (
                            attr(&e, b"numFmtId").and_then(|v| v.parse::<u32>().ok()),
                            attr(&e, b"formatCode"),
                        ) {
                            num_fmts.insert(id, code);
                        }
                    }
                    b"font" if section == 1 => cur_font = Some(FontDef::default()),
                    b"fill" if section == 2 => {
                        in_fill = true;
                        cur_fill_solid = false;
                        cur_fill_fg = None;
                        cur_fill_bg = None;
                    }
                    b"patternFill" if in_fill => {
                        cur_fill_solid = attr(&e, b"patternType").is_some_and(|v| v == "solid");
                    }
                    b"border" if section == 3 => cur_border = Some(CellBorders::default()),
                    b"left" | b"right" | b"top" | b"bottom" if cur_border.is_some() => {
                        cur_edge = set_border_edge_style(l, &e, cur_border.as_mut());
                    }
                    b"xf" if section == 4 => {
                        cur_xf = Some(build_xf(&e, &num_fmts, &fonts, &fills, &borders));
                    }
                    _ => apply_style_leaf(
                        l,
                        &e,
                        theme,
                        &mut cur_font,
                        in_fill && cur_fill_solid,
                        &mut cur_fill_fg,
                        &mut cur_fill_bg,
                        &mut cur_border,
                        cur_edge,
                        &mut cur_xf,
                    ),
                }
            }
            Ok(Event::Empty(e)) => {
                let q = e.name();
                let l = local(q.as_ref());
                if l == b"xf" && section == 4 {
                    xfs.push(build_xf(&e, &num_fmts, &fonts, &fills, &borders));
                } else if l == b"numFmt" && section == 5 {
                    if let (Some(id), Some(code)) = (
                        attr(&e, b"numFmtId").and_then(|v| v.parse::<u32>().ok()),
                        attr(&e, b"formatCode"),
                    ) {
                        num_fmts.insert(id, code);
                    }
                } else if matches!(l, b"left" | b"right" | b"top" | b"bottom")
                    && cur_border.is_some()
                {
                    let _ = set_border_edge_style(l, &e, cur_border.as_mut());
                } else if l == b"border" && section == 3 {
                    borders.push(CellBorders::default());
                } else {
                    apply_style_leaf(
                        l,
                        &e,
                        theme,
                        &mut cur_font,
                        in_fill && cur_fill_solid,
                        &mut cur_fill_fg,
                        &mut cur_fill_bg,
                        &mut cur_border,
                        cur_edge,
                        &mut cur_xf,
                    );
                }
            }
            Ok(Event::End(e)) => {
                let q = e.name();
                match local(q.as_ref()) {
                    b"fonts" | b"fills" | b"borders" | b"cellXfs" | b"numFmts" => section = 0,
                    b"font" if section == 1 => {
                        if let Some(f) = cur_font.take() {
                            fonts.push(f);
                        }
                    }
                    b"fill" if section == 2 => {
                        fills.push(if cur_fill_solid {
                            cur_fill_fg.or(cur_fill_bg)
                        } else {
                            None
                        });
                        in_fill = false;
                    }
                    b"left" | b"right" | b"top" | b"bottom" if cur_border.is_some() => {
                        cur_edge = None;
                    }
                    b"border" if section == 3 => {
                        if let Some(b) = cur_border.take() {
                            borders.push(b);
                        }
                        cur_edge = None;
                    }
                    b"xf" if section == 4 => {
                        if let Some(xf) = cur_xf.take() {
                            xfs.push(xf);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    xfs
}

fn set_border_edge_style(
    l: &[u8],
    e: &BytesStart<'_>,
    cur_border: Option<&mut CellBorders>,
) -> Option<u8> {
    let b = cur_border?;
    let style = match attr(e, b"style").as_deref() {
        Some("thin") | Some("hair") => BorderStyle::Thin,
        Some("medium") | Some("mediumDashed") | Some("slantDashDot") => BorderStyle::Medium,
        Some("thick") => BorderStyle::Thick,
        Some("double") => BorderStyle::Double,
        Some("dashed") | Some("dotted") | Some("dashDot") | Some("dashDotDot") => {
            BorderStyle::Dashed
        }
        Some(_) => BorderStyle::Thin,
        None => BorderStyle::None,
    };
    let (idx, slot) = match l {
        b"left" => (0, &mut b.left),
        b"right" => (1, &mut b.right),
        b"top" => (2, &mut b.top),
        b"bottom" => (3, &mut b.bottom),
        _ => return None,
    };
    slot.style = style;
    Some(idx)
}

fn build_xf(
    e: &BytesStart<'_>,
    num_fmts: &HashMap<u32, String>,
    fonts: &[FontDef],
    fills: &[Option<[u8; 3]>],
    borders: &[CellBorders],
) -> CellStyle {
    let mut style = CellStyle::default();
    if let Some(num_id) = attr(e, b"numFmtId").and_then(|v| v.parse::<u32>().ok()) {
        if num_id != 0 {
            style.num_fmt_id = Some(num_id);
        }
        if let Some(code) = num_fmts.get(&num_id) {
            style.num_fmt = Some(code.clone());
        }
    }
    if let Some(fid) = attr(e, b"fontId").and_then(|v| v.parse::<usize>().ok()) {
        if let Some(f) = fonts.get(fid) {
            style.bold = f.bold;
            style.italic = f.italic;
            style.font_size_pt = f.size_pt;
            style.fg = f.color;
        }
    }
    if let Some(fill_id) = attr(e, b"fillId").and_then(|v| v.parse::<usize>().ok()) {
        if let Some(&rgb) = fills.get(fill_id) {
            style.fill = rgb;
        }
    }
    if let Some(bid) = attr(e, b"borderId").and_then(|v| v.parse::<usize>().ok()) {
        if let Some(&b) = borders.get(bid) {
            style.borders = b;
        }
    }
    style
}

#[allow(clippy::too_many_arguments)]
fn apply_style_leaf(
    l: &[u8],
    e: &BytesStart<'_>,
    theme: &[[u8; 3]; 12],
    cur_font: &mut Option<FontDef>,
    solid_fill: bool,
    cur_fill_fg: &mut Option<[u8; 3]>,
    cur_fill_bg: &mut Option<[u8; 3]>,
    cur_border: &mut Option<CellBorders>,
    cur_edge: Option<u8>,
    cur_xf: &mut Option<CellStyle>,
) {
    if let Some(f) = cur_font.as_mut() {
        match l {
            b"b" => {
                if attr(e, b"val").is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("false")) {
                    f.bold = true;
                }
            }
            b"i" => {
                if attr(e, b"val").is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("false")) {
                    f.italic = true;
                }
            }
            b"sz" => {
                if let Some(pt) = attr(e, b"val").and_then(|v| v.parse::<f32>().ok()) {
                    f.size_pt = Some(pt.clamp(6.0, 48.0));
                }
            }
            b"color" => {
                if let Some(rgb) = extract_color(e, theme) {
                    f.color = Some(rgb);
                }
            }
            _ => {}
        }
        return;
    }
    if solid_fill {
        if l == b"fgColor" {
            if let Some(rgb) = extract_color(e, theme) {
                *cur_fill_fg = Some(rgb);
            }
            return;
        } else if l == b"bgColor" {
            if let Some(rgb) = extract_color(e, theme) {
                *cur_fill_bg = Some(rgb);
            }
            return;
        }
    }
    if let (Some(b), Some(edge), b"color") = (cur_border.as_mut(), cur_edge, l) {
        if let Some(rgb) = extract_color(e, theme) {
            let slot = match edge {
                0 => &mut b.left,
                1 => &mut b.right,
                2 => &mut b.top,
                _ => &mut b.bottom,
            };
            slot.color = Some(rgb);
        }
        return;
    }
    if let Some(xf) = cur_xf.as_mut() {
        if l == b"alignment" {
            if let Some(h) = attr(e, b"horizontal") {
                xf.align = match h.as_str() {
                    "center" | "centerContinuous" | "distributed" => CellAlign::Center,
                    "right" => CellAlign::Right,
                    "left" => CellAlign::Left,
                    _ => CellAlign::Auto,
                };
            }
            if let Some(v) = attr(e, b"vertical") {
                xf.valign = match v.as_str() {
                    "top" => CellVAlign::Top,
                    "center" | "distributed" => CellVAlign::Center,
                    _ => CellVAlign::Bottom,
                };
            }
            if attr(e, b"wrapText").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
                xf.wrap_text = true;
            }
        }
    }
}

fn parse_sheet_extras(xml: &[u8], xfs: &[CellStyle]) -> SheetExtras {
    let mut out = SheetExtras::default();
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let q = e.name();
                match local(q.as_ref()) {
                    b"sheetView" => {
                        if attr(&e, b"showGridLines")
                            .is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("false"))
                        {
                            out.show_gridlines = false;
                        }
                    }
                    b"pane" => {
                        if attr(&e, b"state").is_some_and(|v| v == "frozen" || v == "frozenSplit") {
                            out.frozen_cols = attr(&e, b"xSplit")
                                .and_then(|v| v.parse::<f32>().ok())
                                .map(|n| n.round().clamp(0.0, 8.0) as usize)
                                .unwrap_or(0);
                            out.frozen_rows = attr(&e, b"ySplit")
                                .and_then(|v| v.parse::<f32>().ok())
                                .map(|n| n.round().clamp(0.0, 12.0) as usize)
                                .unwrap_or(0);
                        }
                    }
                    b"sheetFormatPr" => {
                        if let Some(ht) =
                            attr(&e, b"defaultRowHeight").and_then(|v| v.parse::<f32>().ok())
                        {
                            out.default_row_height = ht.clamp(14.0, 120.0);
                        }
                    }
                    b"col" => {
                        if let (Some(min), Some(max)) = (
                            attr(&e, b"min").and_then(|v| v.parse::<usize>().ok()),
                            attr(&e, b"max").and_then(|v| v.parse::<usize>().ok()),
                        ) {
                            let hidden = attr(&e, b"hidden")
                                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                            if let Some(w) = attr(&e, b"width").and_then(|v| v.parse::<f32>().ok())
                            {
                                let px = if hidden {
                                    18.0
                                } else {
                                    (w * 7.6 + 14.0).clamp(42.0, 360.0)
                                };
                                let end = max.min(min.saturating_add(64)).min(256);
                                for c in min.saturating_sub(1)..end {
                                    out.col_widths.insert(c, px);
                                }
                            }
                        }
                    }
                    b"row" => {
                        if let (Some(r), Some(ht)) = (
                            attr(&e, b"r").and_then(|v| v.parse::<usize>().ok()),
                            attr(&e, b"ht").and_then(|v| v.parse::<f32>().ok()),
                        ) {
                            if r > 0 && ht > 0.0 {
                                out.row_heights.insert(r - 1, ht);
                            }
                        }
                    }
                    b"c" => {
                        if let (Some(r_ref), Some(s_idx)) = (
                            attr(&e, b"r"),
                            attr(&e, b"s").and_then(|v| v.parse::<usize>().ok()),
                        ) {
                            if let (Some((r, c)), Some(style)) =
                                (parse_cell_ref(&r_ref), xfs.get(s_idx))
                            {
                                if style.is_styled() {
                                    out.styles.insert((r, c), style.clone());
                                }
                            }
                        }
                    }
                    b"mergeCell" => {
                        if let Some(r_ref) = attr(&e, b"ref") {
                            if let Some(mr) = parse_merge_ref(&r_ref) {
                                out.merges.push(mr);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn parse_merge_ref(r: &str) -> Option<MergedRange> {
    let (a, b) = r.split_once(':')?;
    let (r0, c0) = parse_cell_ref(a)?;
    let (r1, c1) = parse_cell_ref(b)?;
    Some(MergedRange {
        r0: r0.min(r1),
        c0: c0.min(c1),
        r1: r0.max(r1),
        c1: c0.max(c1),
    })
}

fn parse_cell_ref(s: &str) -> Option<(usize, usize)> {
    let mut col = 0usize;
    let mut row_start = 0usize;
    for (i, b) in s.bytes().enumerate() {
        if b.is_ascii_alphabetic() {
            let val = (b.to_ascii_uppercase() - b'A') as usize + 1;
            col = col.checked_mul(26)?.checked_add(val)?;
            row_start = i + 1;
        } else {
            break;
        }
    }
    if col == 0 || row_start >= s.len() {
        return None;
    }
    let row = s.get(row_start..)?.parse::<usize>().ok()?;
    if row == 0 {
        return None;
    }
    Some((row - 1, col - 1))
}

fn parse_hex_rgb(raw: &str) -> Option<[u8; 3]> {
    let hex = raw.trim().trim_start_matches('#');
    let slice = if hex.len() == 8 {
        hex.get(2..8)?
    } else if hex.len() == 6 {
        hex
    } else {
        return None;
    };
    let r = u8::from_str_radix(slice.get(0..2)?, 16).ok()?;
    let g = u8::from_str_radix(slice.get(2..4)?, 16).ok()?;
    let b = u8::from_str_radix(slice.get(4..6)?, 16).ok()?;
    Some([r, g, b])
}

fn extract_color(e: &BytesStart<'_>, theme: &[[u8; 3]; 12]) -> Option<[u8; 3]> {
    if let Some(rgb) = attr(e, b"rgb").as_deref().and_then(parse_hex_rgb) {
        return Some(rgb);
    }
    if let Some(theme_idx) = attr(e, b"theme").and_then(|v| v.parse::<usize>().ok()) {
        let base = *theme.get(theme_idx)?;
        let tint = attr(e, b"tint")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0);
        return Some(apply_tint(base, tint));
    }
    if let Some(idx) = attr(e, b"indexed").and_then(|v| v.parse::<usize>().ok()) {
        return biff8_indexed_color(idx);
    }
    None
}

fn apply_tint([r, g, b]: [u8; 3], tint: f32) -> [u8; 3] {
    let t = tint.clamp(-1.0, 1.0);
    let adj = |c: u8| -> u8 {
        let f = f32::from(c);
        let out = if t < 0.0 {
            f * (1.0 + t)
        } else {
            f + (255.0 - f) * t
        };
        out.round().clamp(0.0, 255.0) as u8
    };
    [adj(r), adj(g), adj(b)]
}

fn attr(e: &BytesStart<'_>, key: &[u8]) -> Option<String> {
    for a in e.attributes().flatten() {
        if local(a.key.as_ref()) == key {
            return String::from_utf8(a.value.into_owned()).ok();
        }
    }
    None
}

fn local(bytes: &[u8]) -> &[u8] {
    match bytes.iter().rposition(|&b| b == b':') {
        Some(pos) => bytes.get(pos + 1..).unwrap_or(bytes),
        None => bytes,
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
    fn maps_sheets_by_workbook_rels_and_extracts_borders_numfmt_freeze() {
        let bytes = make_zip(&[
            (
                "xl/_rels/workbook.xml.rels",
                br#"<Relationships>
                  <Relationship Id="rSheet2" Target="worksheets/sheet2.xml"/>
                  <Relationship Id="rSheet1" Target="/xl/worksheets/sheet1.xml"/>
                </Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                br#"<workbook><sheets>
                  <sheet name="Summary" sheetId="2" r:id="rSheet2"/>
                  <sheet name="RawData" sheetId="1" r:id="rSheet1"/>
                </sheets></workbook>"#,
            ),
            (
                "xl/styles.xml",
                br#"<styleSheet>
                  <numFmts><numFmt numFmtId="164" formatCode="[$Rp-421]#,##0"/></numFmts>
                  <fonts>
                    <font><sz val="11"/></font>
                    <font><b/><i/><sz val="12"/><color rgb="FFFFFFFF"/></font>
                  </fonts>
                  <fills>
                    <fill><patternFill patternType="none"/></fill>
                    <fill><patternFill patternType="gray125"/></fill>
                    <fill><patternFill patternType="solid"><fgColor rgb="FF1F4E78"/></patternFill></fill>
                  </fills>
                  <borders>
                    <border><left/><right/><top/><bottom/></border>
                    <border><left style="thin"/><right style="thin"/><top style="thin"/><bottom style="medium"><color rgb="FF000000"/></bottom></border>
                  </borders>
                  <cellXfs>
                    <xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
                    <xf numFmtId="164" fontId="1" fillId="2" borderId="1"><alignment horizontal="right" vertical="center" wrapText="1"/></xf>
                  </cellXfs>
                </styleSheet>"#,
            ),
            (
                "xl/worksheets/sheet2.xml",
                br#"<worksheet>
                  <sheetViews><sheetView showGridLines="0"><pane xSplit="1" ySplit="2" state="frozen"/></sheetView></sheetViews>
                  <sheetFormatPr defaultRowHeight="20"/>
                  <cols><col min="1" max="1" width="18" customWidth="1"/></cols>
                  <sheetData>
                    <row r="1" ht="28"><c r="A1" s="1"><v>1000</v></c></row>
                  </sheetData>
                  <mergeCells><mergeCell ref="A1:B1"/></mergeCells>
                </worksheet>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                br#"<worksheet><sheetData><row r="1"><c r="A1" s="0"><v>1</v></c></row></sheetData></worksheet>"#,
            ),
        ]);

        let extras = extract_xlsx_extras(&bytes);
        let summary = extras.get("Summary").unwrap();
        assert!(!summary.show_gridlines);
        assert_eq!(summary.frozen_cols, 1);
        assert_eq!(summary.frozen_rows, 2);
        assert_eq!(summary.row_heights.get(&0), Some(&28.0));
        assert_eq!(summary.merges.len(), 1);
        let st = summary.styles.get(&(0, 0)).unwrap();
        assert!(st.bold);
        assert!(st.italic);
        assert!(st.wrap_text);
        assert_eq!(st.valign, CellVAlign::Center);
        assert_eq!(st.align, CellAlign::Right);
        assert_eq!(st.fill, Some([0x1F, 0x4E, 0x78]));
        assert_eq!(st.borders.bottom.style, BorderStyle::Medium);
        assert_eq!(st.num_fmt.as_deref(), Some("[$Rp-421]#,##0"));
    }
}
