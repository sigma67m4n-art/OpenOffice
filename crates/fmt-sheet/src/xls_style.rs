//! Legacy MS-XLS (BIFF8) style, border, number format, column width,
//! row height, freeze pane, and merge extractor via `cfb`.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use crate::{
    biff8_indexed_color, BorderEdge, BorderStyle, CellAlign, CellBorders, CellStyle, CellVAlign,
    MergedRange, SheetExtras,
};

const MAX_STREAM_BYTES: usize = 32 * 1024 * 1024;
const MAX_RECORDS: usize = 2_000_000;

#[derive(Clone, Default)]
struct BiffFont {
    bold: bool,
    italic: bool,
    size_pt: Option<f32>,
    color_idx: usize,
}

#[derive(Clone)]
struct BoundSheet {
    name: String,
    bof_offset: usize,
    is_worksheet: bool,
}

pub(crate) fn extract_xls_extras(bytes: &[u8]) -> HashMap<String, SheetExtras> {
    let Some(stream) = read_workbook_stream(bytes) else {
        return HashMap::new();
    };
    extract_xls_from_stream(&stream)
}

fn read_workbook_stream(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut comp = cfb::CompoundFile::open(Cursor::new(bytes)).ok()?;
    let path = ["/Workbook", "Workbook", "/Book", "Book"]
        .into_iter()
        .find(|p| comp.exists(p))?;
    let entry = comp.open_stream(path).ok()?;
    let mut out = Vec::new();
    entry
        .take((MAX_STREAM_BYTES + 1) as u64)
        .read_to_end(&mut out)
        .ok()?;
    if out.len() > MAX_STREAM_BYTES {
        return None;
    }
    Some(out)
}

fn extract_xls_from_stream(stream: &[u8]) -> HashMap<String, SheetExtras> {
    let mut palette: HashMap<usize, [u8; 3]> = HashMap::new();
    let mut fonts: Vec<BiffFont> = Vec::new();
    let mut formats: HashMap<u32, String> = HashMap::new();
    let mut raw_xfs: Vec<[u8; 20]> = Vec::new();
    let mut sheets: Vec<BoundSheet> = Vec::new();

    // 1. Scan globals substream (BOF 0x0809 .. EOF 0x000A).
    let mut pos = 0usize;
    let mut seen_bof = false;
    for _ in 0..MAX_RECORDS {
        let Some((id, payload, next_pos)) = next_record(stream, pos) else {
            break;
        };
        pos = next_pos;
        match id {
            0x0809 => seen_bof = true,
            0x000A if seen_bof => break,
            0x0092 => parse_palette(payload, &mut palette),
            0x0031 => {
                // MS-XLS §2.4.122: font index 4 is reserved and omitted from the file.
                if fonts.len() == 4 {
                    fonts.push(BiffFont::default());
                }
                if let Some(f) = parse_font(payload) {
                    fonts.push(f);
                }
            }
            0x041E => parse_format(payload, &mut formats),
            0x00E0 => {
                if payload.len() >= 20 {
                    let mut buf = [0u8; 20];
                    if let Some(src) = payload.get(..20) {
                        buf.copy_from_slice(src);
                        raw_xfs.push(buf);
                    }
                }
            }
            0x0085 => {
                if let Some(bs) = parse_boundsheet(payload) {
                    sheets.push(bs);
                }
            }
            _ => {}
        }
    }

    let xfs: Vec<CellStyle> = raw_xfs
        .iter()
        .map(|xf| decode_xf(xf, &fonts, &formats, &palette))
        .collect();

    // 2. Walk each worksheet substream starting at its BOF offset.
    let mut out = HashMap::new();
    for bs in sheets {
        if !bs.is_worksheet {
            continue;
        }
        let extras = parse_sheet_substream(stream, bs.bof_offset, &xfs);
        out.insert(bs.name, extras);
    }
    out
}

fn parse_sheet_substream(stream: &[u8], start_pos: usize, xfs: &[CellStyle]) -> SheetExtras {
    let mut out = SheetExtras::default();
    let mut pos = start_pos;
    let mut depth = 0usize;
    let mut window2_frozen = false;

    for _ in 0..MAX_RECORDS {
        let Some((id, payload, next_pos)) = next_record(stream, pos) else {
            break;
        };
        pos = next_pos;

        if id == 0x0809 {
            depth += 1;
            continue;
        }
        if id == 0x000A {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                break;
            }
            continue;
        }
        if depth != 1 {
            continue;
        }

        match id {
            0x007D => {
                // COLINFO: colFirst (0..2), colLast (2..4), coldx (4..6 in 1/256 char)
                if let (Some(c0), Some(c1), Some(w256)) =
                    (le_u16(payload, 0), le_u16(payload, 2), le_u16(payload, 4))
                {
                    let chars = f32::from(w256) / 256.0;
                    let px = (chars * 7.6 + 14.0).clamp(42.0, 360.0);
                    let first = usize::from(c0);
                    let last = usize::from(c1).min(first.saturating_add(64)).min(255);
                    for c in first..=last {
                        out.col_widths.insert(c, px);
                    }
                }
            }
            0x0225 => {
                // DEFAULTROWHEIGHT
                if let Some(miy) = le_u16(payload, 2) {
                    let pt = f32::from(miy & 0x7FFF) / 20.0;
                    if pt > 4.0 {
                        out.default_row_height = pt.clamp(14.0, 120.0);
                    }
                }
            }
            0x0208 => {
                // ROW: rw (0..2), miyRw (6..8)
                if let (Some(rw), Some(miy)) = (le_u16(payload, 0), le_u16(payload, 6)) {
                    let pt = f32::from(miy & 0x7FFF) / 20.0;
                    if (8.0..=300.0).contains(&pt) {
                        out.row_heights.insert(usize::from(rw), pt);
                    }
                }
            }
            0x00E5 => {
                // MERGECELLS
                if let Some(count) = le_u16(payload, 0) {
                    for i in 0..usize::from(count) {
                        let base = 2 + i * 8;
                        if let (Some(r0), Some(r1), Some(c0), Some(c1)) = (
                            le_u16(payload, base),
                            le_u16(payload, base + 2),
                            le_u16(payload, base + 4),
                            le_u16(payload, base + 6),
                        ) {
                            out.merges.push(MergedRange {
                                r0: usize::from(r0.min(r1)),
                                c0: usize::from(c0.min(c1)),
                                r1: usize::from(r0.max(r1)),
                                c1: usize::from(c0.max(c1)),
                            });
                        }
                    }
                }
            }
            0x023E => {
                // WINDOW2
                if let Some(grbit) = le_u16(payload, 0) {
                    out.show_gridlines = (grbit & 0x0002) != 0;
                    window2_frozen = (grbit & 0x0008) != 0;
                }
            }
            0x0041 => {
                // PANE
                if window2_frozen {
                    if let (Some(x), Some(y)) = (le_u16(payload, 0), le_u16(payload, 2)) {
                        out.frozen_cols = usize::from(x).min(8);
                        out.frozen_rows = usize::from(y).min(12);
                    }
                }
            }
            0x0201 | 0x0203 | 0x0204 | 0x0205 | 0x0006 | 0x00FD | 0x027E => {
                // Single-cell records with [rw: u16][col: u16][ixfe: u16]
                if let (Some(r), Some(c), Some(xf_idx)) =
                    (le_u16(payload, 0), le_u16(payload, 2), le_u16(payload, 4))
                {
                    if let Some(st) = xfs.get(usize::from(xf_idx)) {
                        if st.is_styled() {
                            out.styles
                                .insert((usize::from(r), usize::from(c)), st.clone());
                        }
                    }
                }
            }
            0x00BD => {
                // MULRK: rw(0..2), colFirst(2..4), (ixfe(2), rk(4))*N, colLast(trailing 2B)
                if payload.len() >= 12 {
                    if let (Some(r), Some(c0)) = (le_u16(payload, 0), le_u16(payload, 2)) {
                        let count = (payload.len() - 6) / 6;
                        for i in 0..count {
                            let off = 4 + i * 6;
                            if let Some(xf_idx) = le_u16(payload, off) {
                                if let Some(st) = xfs.get(usize::from(xf_idx)) {
                                    if st.is_styled() {
                                        out.styles.insert(
                                            (usize::from(r), usize::from(c0) + i),
                                            st.clone(),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            0x00BE => {
                // MULBLANK: rw(0..2), colFirst(2..4), ixfe(2)*N, colLast(trailing 2B)
                if payload.len() >= 8 {
                    if let (Some(r), Some(c0)) = (le_u16(payload, 0), le_u16(payload, 2)) {
                        let count = (payload.len() - 6) / 2;
                        for i in 0..count {
                            let off = 4 + i * 2;
                            if let Some(xf_idx) = le_u16(payload, off) {
                                if let Some(st) = xfs.get(usize::from(xf_idx)) {
                                    if st.is_styled() {
                                        out.styles.insert(
                                            (usize::from(r), usize::from(c0) + i),
                                            st.clone(),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    out
}

fn parse_palette(payload: &[u8], palette: &mut HashMap<usize, [u8; 3]>) {
    let Some(count) = le_u16(payload, 0) else {
        return;
    };
    for i in 0..usize::from(count).min(64) {
        let base = 2 + i * 4;
        if let (Some(&r), Some(&g), Some(&b)) = (
            payload.get(base),
            payload.get(base + 1),
            payload.get(base + 2),
        ) {
            palette.insert(8 + i, [r, g, b]);
        }
    }
}

fn parse_font(payload: &[u8]) -> Option<BiffFont> {
    let dy_height = le_u16(payload, 0)?;
    let grbit = le_u16(payload, 2)?;
    let icv = le_u16(payload, 4)?;
    let bls = le_u16(payload, 6)?;
    let size_pt = (f32::from(dy_height) / 20.0).clamp(6.0, 48.0);
    Some(BiffFont {
        bold: bls >= 700,
        italic: (grbit & 0x0002) != 0,
        size_pt: Some(size_pt),
        color_idx: usize::from(icv),
    })
}

fn parse_format(payload: &[u8], formats: &mut HashMap<u32, String>) {
    let Some(id) = le_u16(payload, 0) else {
        return;
    };
    if let Some(code) = payload.get(2..).and_then(read_biff8_unicode_long) {
        formats.insert(u32::from(id), code);
    }
}

fn parse_boundsheet(payload: &[u8]) -> Option<BoundSheet> {
    let bof_offset = le_u32(payload, 0)? as usize;
    let dt = *payload.get(5)?;
    let name = payload.get(6..).and_then(read_biff8_unicode_short)?;
    Some(BoundSheet {
        name,
        bof_offset,
        is_worksheet: dt == 0,
    })
}

fn decode_xf(
    xf: &[u8; 20],
    fonts: &[BiffFont],
    formats: &HashMap<u32, String>,
    palette: &HashMap<usize, [u8; 3]>,
) -> CellStyle {
    let mut style = CellStyle::default();
    let font_idx = usize::from(le_u16(xf, 0).unwrap_or(0));
    let fmt_id = u32::from(le_u16(xf, 2).unwrap_or(0));

    if fmt_id != 0 {
        style.num_fmt_id = Some(fmt_id);
        if let Some(code) = formats.get(&fmt_id) {
            style.num_fmt = Some(code.clone());
        }
    }

    if let Some(f) = fonts.get(font_idx) {
        style.bold = f.bold;
        style.italic = f.italic;
        style.font_size_pt = f.size_pt;
        style.fg = resolve_palette_color(f.color_idx, palette);
    }

    let align_byte = xf[6];
    style.align = match align_byte & 0x07 {
        1 => CellAlign::Left,
        2 | 6 => CellAlign::Center,
        3 => CellAlign::Right,
        _ => CellAlign::Auto,
    };
    style.wrap_text = (align_byte & 0x08) != 0;
    style.valign = match (align_byte >> 4) & 0x07 {
        0 | 3 => CellVAlign::Top,
        1 => CellVAlign::Center,
        _ => CellVAlign::Bottom,
    };

    let border1 = le_u32(xf, 10).unwrap_or(0);
    let border2 = le_u32(xf, 14).unwrap_or(0);
    let pat_colors = le_u16(xf, 18).unwrap_or(0);

    style.borders = CellBorders {
        left: BorderEdge {
            style: map_biff_border((border1 & 0x0F) as u8),
            color: resolve_palette_color(((border1 >> 16) & 0x7F) as usize, palette),
        },
        right: BorderEdge {
            style: map_biff_border(((border1 >> 4) & 0x0F) as u8),
            color: resolve_palette_color(((border1 >> 23) & 0x7F) as usize, palette),
        },
        top: BorderEdge {
            style: map_biff_border(((border1 >> 8) & 0x0F) as u8),
            color: resolve_palette_color((border2 & 0x7F) as usize, palette),
        },
        bottom: BorderEdge {
            style: map_biff_border(((border1 >> 12) & 0x0F) as u8),
            color: resolve_palette_color(((border2 >> 7) & 0x7F) as usize, palette),
        },
    };

    let fls = (border2 >> 26) & 0x3F;
    if fls == 1 {
        let fg_idx = usize::from(pat_colors & 0x7F);
        style.fill = resolve_palette_color(fg_idx, palette);
    }

    style
}

fn map_biff_border(code: u8) -> BorderStyle {
    match code {
        0 => BorderStyle::None,
        1 | 8 | 10 | 12 | 13 => BorderStyle::Thin,
        2 => BorderStyle::Medium,
        3 | 4 | 7 | 9 | 11 => BorderStyle::Dashed,
        5 => BorderStyle::Thick,
        6 => BorderStyle::Double,
        _ => BorderStyle::Thin,
    }
}

fn resolve_palette_color(idx: usize, custom: &HashMap<usize, [u8; 3]>) -> Option<[u8; 3]> {
    if let Some(&rgb) = custom.get(&idx) {
        return Some(rgb);
    }
    biff8_indexed_color(idx)
}

fn next_record(data: &[u8], offset: usize) -> Option<(u16, &[u8], usize)> {
    let id = le_u16(data, offset)?;
    let len = usize::from(le_u16(data, offset + 2)?);
    let end = offset.checked_add(4)?.checked_add(len)?;
    let payload = data.get(offset + 4..end)?;
    Some((id, payload, end))
}

fn read_biff8_unicode_long(buf: &[u8]) -> Option<String> {
    let cch = usize::from(le_u16(buf, 0)?);
    let flags = *buf.get(2)?;
    let mut pos = 3usize;
    if (flags & 0x08) != 0 {
        pos = pos.checked_add(2)?;
    }
    if (flags & 0x04) != 0 {
        pos = pos.checked_add(4)?;
    }
    decode_biff8_chars(buf.get(pos..)?, cch, (flags & 0x01) != 0)
}

fn read_biff8_unicode_short(buf: &[u8]) -> Option<String> {
    let cch = usize::from(*buf.first()?);
    let flags = *buf.get(1)?;
    decode_biff8_chars(buf.get(2..)?, cch, (flags & 0x01) != 0)
}

fn decode_biff8_chars(data: &[u8], cch: usize, utf16: bool) -> Option<String> {
    if utf16 {
        let need = cch.checked_mul(2)?;
        let slice = data.get(..need)?;
        let units: Vec<u16> = slice
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        Some(String::from_utf16_lossy(&units))
    } else {
        let slice = data.get(..cch)?;
        Some(slice.iter().map(|&b| char::from(b)).collect())
    }
}

fn le_u16(buf: &[u8], off: usize) -> Option<u16> {
    let s = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([*s.first()?, *s.get(1)?]))
}

fn le_u32(buf: &[u8], off: usize) -> Option<u32> {
    let s = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([
        *s.first()?,
        *s.get(1)?,
        *s.get(2)?,
        *s.get(3)?,
    ]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn push_rec(dst: &mut Vec<u8>, id: u16, payload: &[u8]) {
        dst.extend_from_slice(&id.to_le_bytes());
        dst.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        dst.extend_from_slice(payload);
    }

    #[test]
    fn parses_biff8_fonts_skipping_index4_xf_palette_and_merges() {
        let mut stream = Vec::new();
        // Global BOF
        push_rec(&mut stream, 0x0809, &[0, 6, 5, 0]);
        // 5 fonts -> indices 0,1,2,3 and then index 5 (index 4 dummy skipped per MS-XLS)
        for i in 0..5 {
            let bls: u16 = if i == 4 { 700 } else { 400 };
            let mut f = vec![0u8; 16];
            f[0..2].copy_from_slice(&240u16.to_le_bytes()); // 12pt
            f[4..6].copy_from_slice(&9u16.to_le_bytes()); // white
            f[6..8].copy_from_slice(&bls.to_le_bytes());
            push_rec(&mut stream, 0x0031, &f);
        }
        // XF 0 referring to font 5, solid fill color index 12 (blue)
        let mut xf = [0u8; 20];
        xf[0..2].copy_from_slice(&5u16.to_le_bytes());
        xf[6] = 0x08 | 0x02; // center + wrapText
        xf[10..14].copy_from_slice(&0x0000_1111u32.to_le_bytes()); // thin borders all around
        xf[14..18].copy_from_slice(&(1u32 << 26).to_le_bytes()); // fls = 1 solid
        xf[18..20].copy_from_slice(&12u16.to_le_bytes()); // icvFore = 12
        push_rec(&mut stream, 0x00E0, &xf);

        // Placeholder BOUNDSHEET (we patch offset after globals EOF)
        let bs_pos = stream.len();
        let mut bs = vec![0u8; 8 + 5];
        bs[6] = 5;
        bs[7] = 0;
        bs[8..13].copy_from_slice(b"Sheet");
        push_rec(&mut stream, 0x0085, &bs);
        push_rec(&mut stream, 0x000A, &[]); // EOF globals

        let sheet_bof = stream.len() as u32;
        stream[bs_pos + 4..bs_pos + 8].copy_from_slice(&sheet_bof.to_le_bytes());

        // Sheet substream
        push_rec(&mut stream, 0x0809, &[0, 6, 0x10, 0]);
        let mut colinfo = [0u8; 12];
        colinfo[4..6].copy_from_slice(&(20u16 * 256).to_le_bytes());
        push_rec(&mut stream, 0x007D, &colinfo);
        let mut merge = Vec::new();
        merge.extend_from_slice(&1u16.to_le_bytes());
        for v in [0u16, 0, 0, 2] {
            merge.extend_from_slice(&v.to_le_bytes());
        }
        push_rec(&mut stream, 0x00E5, &merge);
        let mut cell = [0u8; 10];
        cell[4..6].copy_from_slice(&0u16.to_le_bytes()); // xf 0
        push_rec(&mut stream, 0x027E, &cell);
        push_rec(&mut stream, 0x000A, &[]); // EOF sheet

        let extras = extract_xls_from_stream(&stream);
        let s = extras.get("Sheet").unwrap();
        assert_eq!(s.merges.len(), 1);
        assert!(s.col_widths.contains_key(&0));
        let st = s.styles.get(&(0, 0)).unwrap();
        assert!(st.bold);
        assert!(st.wrap_text);
        assert_eq!(st.align, CellAlign::Center);
        assert_eq!(st.fill, Some([0, 0, 255]));
        assert_eq!(st.borders.top.style, BorderStyle::Thin);
    }
}
