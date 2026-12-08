//! Extracts real XLSX visual metadata that `calamine` omits: cell fills,
//! bold fonts, text colors, horizontal alignment, column widths, and merged
//! cell ranges from `xl/styles.xml` and `xl/worksheets/sheetN.xml`.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::{CellAlign, CellStyle, MergedRange};

const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;

/// Default Office theme palette (indices 0..=9) for cells using `theme="N"`.
const OFFICE_THEME: [[u8; 3]; 10] = [
    [255, 255, 255], // 0: lt1 (white)
    [0, 0, 0],       // 1: dk1 (black)
    [231, 230, 230], // 2: lt2
    [68, 84, 106],   // 3: dk2
    [68, 114, 196],  // 4: accent1 (blue)
    [237, 125, 49],  // 5: accent2 (orange)
    [165, 165, 165], // 6: accent3 (gray)
    [255, 192, 0],   // 7: accent4 (gold)
    [91, 155, 213],  // 8: accent5 (sky)
    [112, 173, 71],  // 9: accent6 (green)
];

#[derive(Default)]
pub struct SheetExtras {
    pub styles: HashMap<(usize, usize), CellStyle>,
    pub merges: Vec<MergedRange>,
    pub col_widths: HashMap<usize, f32>,
}

#[derive(Clone, Default)]
struct FontDef {
    bold: bool,
    color: Option<[u8; 3]>,
}

pub fn extract_xlsx_extras(bytes: &[u8]) -> Vec<SheetExtras> {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Vec::new();
    };

    let xfs = read_part(&mut archive, "xl/styles.xml")
        .map(|xml| parse_styles(&xml))
        .unwrap_or_default();

    let mut sheet_paths: Vec<(usize, String)> = archive
        .file_names()
        .filter_map(|n| {
            let num = n
                .strip_prefix("xl/worksheets/sheet")?
                .strip_suffix(".xml")?
                .parse::<usize>()
                .ok()?;
            Some((num, n.to_owned()))
        })
        .collect();
    sheet_paths.sort();

    sheet_paths
        .into_iter()
        .map(|(_, path)| {
            read_part(&mut archive, &path)
                .map(|xml| parse_sheet_extras(&xml, &xfs))
                .unwrap_or_default()
        })
        .collect()
}

fn read_part(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let entry = archive.by_name(name).ok()?;
    let mut out = Vec::new();
    entry.take(MAX_XML_BYTES).read_to_end(&mut out).ok()?;
    Some(out)
}

fn parse_styles(xml: &[u8]) -> Vec<CellStyle> {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();

    let mut fonts: Vec<FontDef> = Vec::new();
    let mut fills: Vec<Option<[u8; 3]>> = Vec::new();
    let mut xfs: Vec<CellStyle> = Vec::new();

    let mut section = 0u8; // 1=fonts, 2=fills, 3=cellXfs
    let mut cur_font: Option<FontDef> = None;
    let mut cur_fill_solid = false;
    let mut cur_fill_rgb: Option<[u8; 3]> = None;
    let mut in_fill = false;
    let mut cur_xf: Option<CellStyle> = None;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let q = e.name();
                let l = local(q.as_ref());
                match l {
                    b"fonts" => section = 1,
                    b"fills" => section = 2,
                    b"cellXfs" => section = 3,
                    b"font" if section == 1 => cur_font = Some(FontDef::default()),
                    b"fill" if section == 2 => {
                        in_fill = true;
                        cur_fill_solid = false;
                        cur_fill_rgb = None;
                    }
                    b"patternFill" if in_fill => {
                        cur_fill_solid = attr(&e, b"patternType").is_some_and(|v| v == "solid");
                    }
                    b"xf" if section == 3 => cur_xf = Some(build_xf(&e, &fonts, &fills)),
                    _ => apply_style_leaf(
                        l,
                        &e,
                        &mut cur_font,
                        in_fill,
                        cur_fill_solid,
                        &mut cur_fill_rgb,
                        &mut cur_xf,
                    ),
                }
            }
            Ok(Event::Empty(e)) => {
                let q = e.name();
                let l = local(q.as_ref());
                if l == b"xf" && section == 3 {
                    xfs.push(build_xf(&e, &fonts, &fills));
                } else {
                    apply_style_leaf(
                        l,
                        &e,
                        &mut cur_font,
                        in_fill,
                        cur_fill_solid,
                        &mut cur_fill_rgb,
                        &mut cur_xf,
                    );
                }
            }
            Ok(Event::End(e)) => {
                let q = e.name();
                match local(q.as_ref()) {
                    b"fonts" | b"fills" | b"cellXfs" => section = 0,
                    b"font" if section == 1 => {
                        if let Some(f) = cur_font.take() {
                            fonts.push(f);
                        }
                    }
                    b"fill" if section == 2 => {
                        fills.push(if cur_fill_solid { cur_fill_rgb } else { None });
                        in_fill = false;
                    }
                    b"xf" if section == 3 => {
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

fn build_xf(e: &BytesStart<'_>, fonts: &[FontDef], fills: &[Option<[u8; 3]>]) -> CellStyle {
    let mut style = CellStyle::default();
    if let Some(fid) = attr(e, b"fontId").and_then(|v| v.parse::<usize>().ok()) {
        if let Some(f) = fonts.get(fid) {
            style.bold = f.bold;
            style.fg = f.color;
        }
    }
    if let Some(fill_id) = attr(e, b"fillId").and_then(|v| v.parse::<usize>().ok()) {
        // Fill IDs 0 and 1 are Excel built-in none / gray125; only >= 2 are real fills.
        if fill_id >= 2 {
            if let Some(&rgb) = fills.get(fill_id) {
                style.fill = rgb;
            }
        }
    }
    style
}

fn apply_style_leaf(
    l: &[u8],
    e: &BytesStart<'_>,
    cur_font: &mut Option<FontDef>,
    in_fill: bool,
    cur_fill_solid: bool,
    cur_fill_rgb: &mut Option<[u8; 3]>,
    cur_xf: &mut Option<CellStyle>,
) {
    if let Some(f) = cur_font.as_mut() {
        match l {
            b"b" => {
                if attr(e, b"val").is_none_or(|v| v != "0" && v != "false") {
                    f.bold = true;
                }
            }
            b"color" => {
                if let Some(rgb) = extract_color(e) {
                    f.color = Some(rgb);
                }
            }
            _ => {}
        }
        return;
    }
    if in_fill && cur_fill_solid && l == b"fgColor" {
        if let Some(rgb) = extract_color(e) {
            *cur_fill_rgb = Some(rgb);
        }
        return;
    }
    if let Some(xf) = cur_xf.as_mut() {
        if l == b"alignment" {
            if let Some(h) = attr(e, b"horizontal") {
                xf.align = match h.as_str() {
                    "center" | "centerContinuous" => CellAlign::Center,
                    "right" => CellAlign::Right,
                    "left" => CellAlign::Left,
                    _ => CellAlign::Auto,
                };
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
                    b"col" => {
                        if let (Some(min), Some(max), Some(w)) = (
                            attr(&e, b"min").and_then(|v| v.parse::<usize>().ok()),
                            attr(&e, b"max").and_then(|v| v.parse::<usize>().ok()),
                            attr(&e, b"width").and_then(|v| v.parse::<f32>().ok()),
                        ) {
                            let px = (w * 7.8 + 18.0).clamp(48.0, 320.0);
                            let end = max.min(min.saturating_add(64)).min(256);
                            for c in min.saturating_sub(1)..end {
                                out.col_widths.insert(c, px);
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

fn extract_color(e: &BytesStart<'_>) -> Option<[u8; 3]> {
    if let Some(rgb) = attr(e, b"rgb") {
        let hex = rgb.trim();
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
        return Some([r, g, b]);
    }
    if let Some(theme) = attr(e, b"theme").and_then(|v| v.parse::<usize>().ok()) {
        let base = *OFFICE_THEME.get(theme)?;
        let tint = attr(e, b"tint")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0);
        return Some(apply_tint(base, tint));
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
