//! Rich DOCX parser (ECMA-376 WordprocessingML):
//! - `word/theme/theme1.xml` color scheme + `themeTint` / `themeShade`
//! - `word/styles.xml` `<w:docDefaults>` and full `<w:basedOn>` inheritance
//! - `word/numbering.xml` multi-level counters (decimal, roman, alpha, bullets)
//! - `<mc:AlternateContent>` `<mc:Fallback>` & field code subtree filtering
//! - `<w:sectPr>` page size, margins, and headers / footers
//! - Tables: `<w:tblGrid>`, `<w:tblBorders>`, `<w:tcBorders>`, `<w:vMerge>`, inline images
//! - `<wp:extent>` physical image sizing

use std::collections::HashMap;
use std::io::{Cursor, Read};

use guard::Limits;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::{
    local_name, parse_hex_rgb, Align, BorderKind, BorderSide, BoxBorders, CellContent, CellVAlign,
    DocBlock, DocError, DocImage, PageSetup, Paragraph, RichDocument, RunStyle, Table,
    TableBorders, TableCell, TableRow, TextRun,
};

const MAX_IMAGES: usize = 64;
const MAX_IMAGE_BYTES: usize = 12 * 1024 * 1024;
const MAX_TABLE_DEPTH: usize = 4;

#[derive(Debug, Clone)]
struct ThemeColors {
    colors: HashMap<String, [u8; 3]>,
}

impl Default for ThemeColors {
    fn default() -> Self {
        let mut colors = HashMap::new();
        colors.insert("dk1".into(), [0, 0, 0]);
        colors.insert("lt1".into(), [255, 255, 255]);
        colors.insert("dk2".into(), [68, 84, 106]);
        colors.insert("lt2".into(), [231, 230, 230]);
        colors.insert("accent1".into(), [68, 114, 196]);
        colors.insert("accent2".into(), [237, 125, 49]);
        colors.insert("accent3".into(), [165, 165, 165]);
        colors.insert("accent4".into(), [255, 192, 0]);
        colors.insert("accent5".into(), [91, 155, 213]);
        colors.insert("accent6".into(), [112, 173, 71]);
        colors.insert("hlink".into(), [5, 99, 193]);
        colors.insert("folhlink".into(), [149, 79, 114]);
        ThemeColors { colors }
    }
}

impl ThemeColors {
    fn get(&self, name: &str) -> Option<[u8; 3]> {
        let key = match name.to_ascii_lowercase().as_str() {
            "text1" | "tx1" | "dark1" => "dk1",
            "background1" | "bg1" | "light1" => "lt1",
            "text2" | "tx2" | "dark2" => "dk2",
            "background2" | "bg2" | "light2" => "lt2",
            "followedhyperlink" => "folhlink",
            "hyperlink" => "hlink",
            other => return self.colors.get(other).copied(),
        };
        self.colors.get(key).copied()
    }
}

#[derive(Debug, Clone, Default)]
struct RunPatch {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    caps: Option<bool>,
    size_pt: Option<f32>,
    color: Option<[u8; 3]>,
    highlight: Option<[u8; 3]>,
}

impl RunPatch {
    fn merge_from(&mut self, child: &RunPatch) {
        if child.bold.is_some() {
            self.bold = child.bold;
        }
        if child.italic.is_some() {
            self.italic = child.italic;
        }
        if child.underline.is_some() {
            self.underline = child.underline;
        }
        if child.strike.is_some() {
            self.strike = child.strike;
        }
        if child.caps.is_some() {
            self.caps = child.caps;
        }
        if child.size_pt.is_some() {
            self.size_pt = child.size_pt;
        }
        if child.color.is_some() {
            self.color = child.color;
        }
        if child.highlight.is_some() {
            self.highlight = child.highlight;
        }
    }

    fn apply_to(&self, dst: &mut RunStyle) {
        if let Some(v) = self.bold {
            dst.bold = v;
        }
        if let Some(v) = self.italic {
            dst.italic = v;
        }
        if let Some(v) = self.underline {
            dst.underline = v;
        }
        if let Some(v) = self.strike {
            dst.strike = v;
        }
        if let Some(v) = self.caps {
            dst.caps = v;
        }
        if let Some(v) = self.size_pt {
            dst.size_pt = Some(v);
        }
        if let Some(v) = self.color {
            dst.color = Some(v);
        }
        if let Some(v) = self.highlight {
            dst.highlight = Some(v);
        }
    }
}

#[derive(Debug, Clone, Default)]
struct ParaPatch {
    heading: Option<u8>,
    align: Option<Align>,
    space_before_pt: Option<f32>,
    space_after_pt: Option<f32>,
    line_spacing: Option<f32>,
    indent_left_pt: Option<f32>,
    indent_right_pt: Option<f32>,
    first_line_pt: Option<f32>,
    shading: Option<[u8; 3]>,
    borders: BoxBorders,
    num_id: Option<String>,
    ilvl: Option<u8>,
}

impl ParaPatch {
    fn merge_from(&mut self, child: &ParaPatch) {
        if child.heading.is_some() {
            self.heading = child.heading;
        }
        if child.align.is_some() {
            self.align = child.align;
        }
        if child.space_before_pt.is_some() {
            self.space_before_pt = child.space_before_pt;
        }
        if child.space_after_pt.is_some() {
            self.space_after_pt = child.space_after_pt;
        }
        if child.line_spacing.is_some() {
            self.line_spacing = child.line_spacing;
        }
        if child.indent_left_pt.is_some() {
            self.indent_left_pt = child.indent_left_pt;
        }
        if child.indent_right_pt.is_some() {
            self.indent_right_pt = child.indent_right_pt;
        }
        if child.first_line_pt.is_some() {
            self.first_line_pt = child.first_line_pt;
        }
        if child.shading.is_some() {
            self.shading = child.shading;
        }
        if child.borders.top.is_some() {
            self.borders.top = child.borders.top;
        }
        if child.borders.bottom.is_some() {
            self.borders.bottom = child.borders.bottom;
        }
        if child.borders.left.is_some() {
            self.borders.left = child.borders.left;
        }
        if child.borders.right.is_some() {
            self.borders.right = child.borders.right;
        }
        if child.num_id.is_some() {
            self.num_id = child.num_id.clone();
        }
        if child.ilvl.is_some() {
            self.ilvl = child.ilvl;
        }
    }

    fn apply_to(&self, p: &mut Paragraph) {
        if let Some(h) = self.heading {
            p.heading = h;
        }
        if let Some(a) = self.align {
            p.align = a;
        }
        if let Some(sb) = self.space_before_pt {
            p.space_before_pt = sb;
        }
        if let Some(sa) = self.space_after_pt {
            p.space_after_pt = sa;
        }
        if let Some(ls) = self.line_spacing {
            p.line_spacing = Some(ls);
        }
        if let Some(il) = self.indent_left_pt {
            p.indent_left_pt = il;
        }
        if let Some(ir) = self.indent_right_pt {
            p.indent_right_pt = ir;
        }
        if let Some(fl) = self.first_line_pt {
            p.first_line_pt = fl;
        }
        if let Some(sh) = self.shading {
            p.shading = Some(sh);
        }
        if self.borders.top.is_some() {
            p.borders.top = self.borders.top;
        }
        if self.borders.bottom.is_some() {
            p.borders.bottom = self.borders.bottom;
        }
        if self.borders.left.is_some() {
            p.borders.left = self.borders.left;
        }
        if self.borders.right.is_some() {
            p.borders.right = self.borders.right;
        }
    }
}

#[derive(Debug, Clone, Default)]
struct RawStyle {
    style_type: String,
    is_default: bool,
    based_on: Option<String>,
    name: Option<String>,
    para: ParaPatch,
    run: RunPatch,
    tbl_borders: TableBorders,
    tbl_margin_x: Option<f32>,
    tbl_margin_y: Option<f32>,
}

#[derive(Debug, Clone, Default)]
struct ResolvedStyle {
    para: ParaPatch,
    run: RunPatch,
    tbl_borders: TableBorders,
    tbl_margin_x: Option<f32>,
    tbl_margin_y: Option<f32>,
}

struct StyleSheet {
    doc_para: ParaPatch,
    doc_run: RunPatch,
    default_para_id: Option<String>,
    styles: HashMap<String, ResolvedStyle>,
}

impl Default for StyleSheet {
    fn default() -> Self {
        StyleSheet {
            doc_para: ParaPatch::default(),
            doc_run: RunPatch {
                size_pt: Some(11.0),
                ..RunPatch::default()
            },
            default_para_id: None,
            styles: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct NumberLevel {
    start: usize,
    num_fmt: String,
    lvl_text: String,
    indent_left_pt: Option<f32>,
    first_line_pt: Option<f32>,
}

impl Default for NumberLevel {
    fn default() -> Self {
        NumberLevel {
            start: 1,
            num_fmt: "bullet".into(),
            lvl_text: "•".into(),
            indent_left_pt: None,
            first_line_pt: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct NumInstance {
    abstract_id: String,
    start_overrides: HashMap<u8, usize>,
}

#[derive(Default)]
struct Numbering {
    abstract_nums: HashMap<String, HashMap<u8, NumberLevel>>,
    nums: HashMap<String, NumInstance>,
}

impl Numbering {
    fn format_marker(
        &self,
        num_id: &str,
        ilvl: u8,
        counters: &mut HashMap<String, [Option<usize>; 9]>,
    ) -> (String, Option<f32>, Option<f32>) {
        let lvl = ilvl.min(8) as usize;
        let state = counters.entry(num_id.to_owned()).or_insert([None; 9]);

        let inst = self.nums.get(num_id);
        let levels = inst.and_then(|i| self.abstract_nums.get(&i.abstract_id));
        let lvl_def = levels.and_then(|m| m.get(&(lvl as u8)));

        let start = inst
            .and_then(|i| i.start_overrides.get(&(lvl as u8)).copied())
            .or_else(|| lvl_def.map(|d| d.start))
            .unwrap_or(1);

        if let Some(slot) = state.get_mut(lvl) {
            *slot = Some(match *slot {
                None => start,
                Some(v) => v.saturating_add(1),
            });
        }
        for slot in state.iter_mut().skip(lvl + 1) {
            *slot = None;
        }

        let Some(lvl_def) = lvl_def else {
            let marker = if lvl == 0 { "•" } else { "◦" }.to_owned();
            return (marker, None, None);
        };

        if lvl_def.num_fmt.eq_ignore_ascii_case("none") {
            return (String::new(), lvl_def.indent_left_pt, lvl_def.first_line_pt);
        }

        if lvl_def.num_fmt.eq_ignore_ascii_case("bullet") {
            let b = normalize_bullet(&lvl_def.lvl_text, lvl);
            return (b, lvl_def.indent_left_pt, lvl_def.first_line_pt);
        }

        let out = render_lvl_text(&lvl_def.lvl_text, levels, state);
        (out, lvl_def.indent_left_pt, lvl_def.first_line_pt)
    }
}

struct TableBuild {
    table: Table,
    current_row: Option<TableRow>,
    current_cell: Option<TableCell>,
}

#[derive(Default)]
struct SectionMeta {
    page_setup: PageSetup,
    header_rel_id: Option<String>,
    header_is_default: bool,
    footer_rel_id: Option<String>,
    footer_is_default: bool,
}

pub fn parse(bytes: &[u8], limits: &Limits) -> Result<RichDocument, DocError> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| DocError::Container(e.to_string()))?;

    let mut inflated = 0u64;
    let theme = read_zip_part(&mut archive, "word/theme/theme1.xml", limits, &mut inflated)
        .ok()
        .flatten()
        .map(|xml| parse_theme(&xml))
        .unwrap_or_default();

    let styles = read_zip_part(&mut archive, "word/styles.xml", limits, &mut inflated)
        .ok()
        .flatten()
        .map(|xml| parse_styles(&xml, &theme))
        .unwrap_or_default();

    let numbering = read_zip_part(&mut archive, "word/numbering.xml", limits, &mut inflated)
        .ok()
        .flatten()
        .map(|xml| parse_numbering(&xml))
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
    let mut section_meta = SectionMeta::default();

    parse_body(
        &doc_xml,
        &mut archive,
        limits,
        &mut inflated,
        &theme,
        &styles,
        &numbering,
        &rels,
        &mut blocks,
        &mut section_meta,
        &mut partial,
        &mut truncated,
        &mut chars_used,
        &mut images_left,
    );

    if blocks.is_empty() {
        return Err(DocError::Empty);
    }

    let header = section_meta
        .header_rel_id
        .as_deref()
        .and_then(|id| rels.get(id))
        .and_then(|path| {
            read_zip_part(&mut archive, path, limits, &mut inflated)
                .ok()
                .flatten()
        })
        .map(|xml| extract_hf_paragraphs(&xml, &theme, &styles))
        .unwrap_or_default();

    let footer = section_meta
        .footer_rel_id
        .as_deref()
        .and_then(|id| rels.get(id))
        .and_then(|path| {
            read_zip_part(&mut archive, path, limits, &mut inflated)
                .ok()
                .flatten()
        })
        .map(|xml| extract_hf_paragraphs(&xml, &theme, &styles))
        .unwrap_or_default();

    Ok(RichDocument {
        blocks,
        header,
        footer,
        page_setup: section_meta.page_setup,
        default_size_pt: styles.doc_run.size_pt.unwrap_or(11.0),
        partial,
        truncated,
    })
}

#[allow(clippy::too_many_arguments)]
fn parse_body(
    doc_xml: &[u8],
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    limits: &Limits,
    inflated: &mut u64,
    theme: &ThemeColors,
    styles: &StyleSheet,
    numbering: &Numbering,
    rels: &HashMap<String, String>,
    blocks: &mut Vec<DocBlock>,
    section_meta: &mut SectionMeta,
    partial: &mut bool,
    truncated: &mut bool,
    chars_used: &mut usize,
    images_left: &mut usize,
) {
    let mut reader = Reader::from_reader(doc_xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();

    let mut in_body = false;
    let mut skip_depth = 0usize;

    let mut tables: Vec<TableBuild> = Vec::new();
    let mut in_tbl_pr = false;
    let mut in_tbl_borders = false;
    let mut in_tbl_cell_mar = false;
    let mut in_tc_pr = false;
    let mut in_tc_borders = false;
    let mut in_sect_pr = false;

    let mut current_para: Option<Paragraph> = None;
    let mut in_p_pr = false;
    let mut in_p_bdr = false;
    let mut in_num_pr = false;

    let mut in_run = false;
    let mut in_r_pr = false;
    let mut in_text = false;
    let mut run_style = RunStyle::default();
    let mut para_base_run = RunStyle::default();
    let mut run_text = String::new();

    let mut list_counters: HashMap<String, [Option<usize>; 9]> = HashMap::new();
    let mut inline_num_id: Option<String> = None;
    let mut inline_ilvl: Option<u8> = None;
    let mut style_num_id: Option<String> = None;
    let mut style_ilvl: Option<u8> = None;
    let mut pending_img_size: Option<(Option<f32>, Option<f32>)> = None;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                if skip_depth > 0 {
                    skip_depth += 1;
                    continue;
                }
                let qname = e.name();
                let lname = local_name(qname.as_ref());
                if lname == b"body" {
                    in_body = true;
                    continue;
                }
                if !in_body {
                    continue;
                }
                if matches!(lname, b"Fallback" | b"del" | b"instrText" | b"fldData") {
                    skip_depth = 1;
                    continue;
                }

                match lname {
                    b"sectPr" if tables.is_empty() => in_sect_pr = true,
                    b"tbl" if tables.len() < MAX_TABLE_DEPTH => {
                        tables.push(TableBuild {
                            table: Table::default(),
                            current_row: None,
                            current_cell: None,
                        });
                    }
                    b"tblPr" if !tables.is_empty() => in_tbl_pr = true,
                    b"tblBorders" if in_tbl_pr => {
                        in_tbl_borders = true;
                        if let Some(tb) = tables.last_mut() {
                            tb.table.borders.explicit = true;
                        }
                    }
                    b"tblCellMar" if in_tbl_pr => in_tbl_cell_mar = true,
                    b"tr" if !tables.is_empty() => {
                        if let Some(tb) = tables.last_mut() {
                            tb.current_row = Some(TableRow::default());
                        }
                    }
                    b"tc" if tables.last().is_some_and(|t| t.current_row.is_some()) => {
                        if let Some(tb) = tables.last_mut() {
                            tb.current_cell = Some(TableCell {
                                col_span: 1,
                                ..TableCell::default()
                            });
                        }
                    }
                    b"tcPr" if tables.last().is_some_and(|t| t.current_cell.is_some()) => {
                        in_tc_pr = true;
                    }
                    b"tcBorders" if in_tc_pr => in_tc_borders = true,
                    b"p" => {
                        let (p, base_run, s_num, s_ilvl) = new_paragraph(styles);
                        current_para = Some(p);
                        para_base_run = base_run;
                        inline_num_id = None;
                        inline_ilvl = None;
                        style_num_id = s_num;
                        style_ilvl = s_ilvl;
                    }
                    b"pPr" if current_para.is_some() => in_p_pr = true,
                    b"pBdr" if in_p_pr => in_p_bdr = true,
                    b"numPr" if in_p_pr => in_num_pr = true,
                    b"r" if current_para.is_some() => {
                        in_run = true;
                        run_style = para_base_run.clone();
                        run_text.clear();
                    }
                    b"rPr" if in_run => in_r_pr = true,
                    b"t" | b"delText" if in_run => in_text = true,
                    b"extent" => pending_img_size = parse_extent(&e),
                    b"blip" | b"imagedata" => {
                        let dims = pending_img_size.take();
                        if let Some(img) =
                            load_rel_image(&e, dims, rels, archive, limits, inflated, images_left)
                        {
                            attach_image(
                                img,
                                &mut run_text,
                                &run_style,
                                &mut current_para,
                                &mut tables,
                                blocks,
                            );
                        }
                    }
                    _ => handle_elem(
                        lname,
                        &e,
                        theme,
                        styles,
                        in_sect_pr,
                        in_tbl_pr,
                        in_tbl_borders,
                        in_tbl_cell_mar,
                        in_tc_pr,
                        in_tc_borders,
                        in_p_pr,
                        in_p_bdr,
                        in_num_pr,
                        in_r_pr,
                        &mut tables,
                        &mut current_para,
                        &mut para_base_run,
                        &mut run_style,
                        &mut inline_num_id,
                        &mut inline_ilvl,
                        &mut style_num_id,
                        &mut style_ilvl,
                        section_meta,
                    ),
                }
            }
            Ok(Event::Empty(e)) => {
                if !in_body || skip_depth > 0 {
                    continue;
                }
                let qname = e.name();
                let lname = local_name(qname.as_ref());
                match lname {
                    b"br" if in_run => {
                        let is_page = attr_val(&e, b"type").is_some_and(|v| v == "page");
                        if is_page && tables.is_empty() {
                            flush_run(&mut run_text, &run_style, &mut current_para);
                            if let Some(p) = current_para.take() {
                                if !p.is_empty() {
                                    blocks.push(DocBlock::Paragraph(p));
                                }
                            }
                            blocks.push(DocBlock::PageBreak);
                            let (p, base_run, _, _) = new_paragraph(styles);
                            current_para = Some(p);
                            para_base_run = base_run;
                        } else {
                            push_chars(
                                &mut run_text,
                                "\n",
                                chars_used,
                                limits.max_text_chars,
                                truncated,
                            );
                        }
                    }
                    b"cr" if in_run => {
                        push_chars(
                            &mut run_text,
                            "\n",
                            chars_used,
                            limits.max_text_chars,
                            truncated,
                        );
                    }
                    b"tab" if in_run => {
                        push_chars(
                            &mut run_text,
                            "    ",
                            chars_used,
                            limits.max_text_chars,
                            truncated,
                        );
                    }
                    b"extent" => pending_img_size = parse_extent(&e),
                    b"blip" | b"imagedata" => {
                        let dims = pending_img_size.take();
                        if let Some(img) =
                            load_rel_image(&e, dims, rels, archive, limits, inflated, images_left)
                        {
                            attach_image(
                                img,
                                &mut run_text,
                                &run_style,
                                &mut current_para,
                                &mut tables,
                                blocks,
                            );
                        }
                    }
                    _ => handle_elem(
                        lname,
                        &e,
                        theme,
                        styles,
                        in_sect_pr,
                        in_tbl_pr,
                        in_tbl_borders,
                        in_tbl_cell_mar,
                        in_tc_pr,
                        in_tc_borders,
                        in_p_pr,
                        in_p_bdr,
                        in_num_pr,
                        in_r_pr,
                        &mut tables,
                        &mut current_para,
                        &mut para_base_run,
                        &mut run_style,
                        &mut inline_num_id,
                        &mut inline_ilvl,
                        &mut style_num_id,
                        &mut style_ilvl,
                        section_meta,
                    ),
                }
            }
            Ok(Event::Text(e)) if in_text && skip_depth == 0 => {
                if let Ok(t) = e.unescape() {
                    push_chars(
                        &mut run_text,
                        &t,
                        chars_used,
                        limits.max_text_chars,
                        truncated,
                    );
                }
            }
            Ok(Event::End(e)) => {
                if skip_depth > 0 {
                    skip_depth -= 1;
                    continue;
                }
                let qname = e.name();
                let lname = local_name(qname.as_ref());
                match lname {
                    b"body" => in_body = false,
                    b"sectPr" => in_sect_pr = false,
                    b"t" | b"delText" => in_text = false,
                    b"rPr" => in_r_pr = false,
                    b"r" => {
                        flush_run(&mut run_text, &run_style, &mut current_para);
                        in_run = false;
                        in_r_pr = false;
                        in_text = false;
                    }
                    b"numPr" => in_num_pr = false,
                    b"pBdr" => in_p_bdr = false,
                    b"pPr" => {
                        in_p_pr = false;
                        in_p_bdr = false;
                        in_num_pr = false;
                        let effective_num_id = match inline_num_id.take() {
                            Some(id) if id == "0" => None,
                            Some(id) => Some(id),
                            None => style_num_id.take(),
                        };
                        let effective_ilvl = inline_ilvl.take().or(style_ilvl.take()).unwrap_or(0);
                        if let (Some(num_id), Some(p)) = (effective_num_id, current_para.as_mut()) {
                            p.indent_level = effective_ilvl.min(6);
                            let (marker, lvl_left, lvl_first) = numbering.format_marker(
                                &num_id,
                                effective_ilvl,
                                &mut list_counters,
                            );
                            if !marker.is_empty() {
                                p.list_marker = Some(marker);
                            }
                            if p.indent_left_pt == 0.0 {
                                p.indent_left_pt = lvl_left
                                    .unwrap_or_else(|| (f32::from(p.indent_level) + 1.0) * 18.0);
                            }
                            if p.first_line_pt == 0.0 {
                                if let Some(fl) = lvl_first {
                                    p.first_line_pt = fl;
                                }
                            }
                        }
                    }
                    b"p" => {
                        if let Some(p) = current_para.take() {
                            if let Some(cell) =
                                tables.last_mut().and_then(|t| t.current_cell.as_mut())
                            {
                                if !p.is_empty() {
                                    cell.content.push(CellContent::Paragraph(p));
                                }
                            } else if !p.is_empty() {
                                blocks.push(DocBlock::Paragraph(p));
                            }
                        }
                    }
                    b"tcBorders" => in_tc_borders = false,
                    b"tcPr" => {
                        in_tc_pr = false;
                        in_tc_borders = false;
                    }
                    b"tc" => {
                        if let Some(tb) = tables.last_mut() {
                            if let (Some(cell), Some(row)) =
                                (tb.current_cell.take(), tb.current_row.as_mut())
                            {
                                row.cells.push(cell);
                            }
                        }
                    }
                    b"tr" => {
                        if let Some(tb) = tables.last_mut() {
                            if let Some(row) = tb.current_row.take() {
                                let cols: usize = row.cells.iter().map(|c| c.col_span.max(1)).sum();
                                tb.table.col_count = tb.table.col_count.max(cols);
                                tb.table.rows.push(row);
                            }
                        }
                    }
                    b"tblBorders" => in_tbl_borders = false,
                    b"tblCellMar" => in_tbl_cell_mar = false,
                    b"tblPr" => {
                        in_tbl_pr = false;
                        in_tbl_borders = false;
                        in_tbl_cell_mar = false;
                    }
                    b"tbl" => {
                        if let Some(tb) = tables.pop() {
                            if !tb.table.rows.is_empty() {
                                if let Some(outer_cell) =
                                    tables.last_mut().and_then(|t| t.current_cell.as_mut())
                                {
                                    for row in tb.table.rows {
                                        for c in row.cells {
                                            outer_cell.content.extend(c.content);
                                        }
                                    }
                                } else {
                                    blocks.push(DocBlock::Table(tb.table));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => {
                *partial = true;
                break;
            }
            _ => {}
        }
        if *truncated {
            break;
        }
    }
}

fn new_paragraph(styles: &StyleSheet) -> (Paragraph, RunStyle, Option<String>, Option<u8>) {
    let mut p = Paragraph {
        space_after_pt: 6.0,
        ..Paragraph::default()
    };
    let mut run = RunStyle::default();
    styles.doc_para.apply_to(&mut p);
    styles.doc_run.apply_to(&mut run);

    let mut s_num = None;
    let mut s_ilvl = None;
    if let Some(def_id) = styles.default_para_id.as_deref() {
        if let Some(resolved) = styles.styles.get(def_id) {
            resolved.para.apply_to(&mut p);
            resolved.run.apply_to(&mut run);
            s_num.clone_from(&resolved.para.num_id);
            s_ilvl = resolved.para.ilvl;
        }
    }
    (p, run, s_num, s_ilvl)
}

#[allow(clippy::too_many_arguments)]
fn handle_elem(
    lname: &[u8],
    e: &BytesStart<'_>,
    theme: &ThemeColors,
    styles: &StyleSheet,
    in_sect_pr: bool,
    in_tbl_pr: bool,
    in_tbl_borders: bool,
    in_tbl_cell_mar: bool,
    in_tc_pr: bool,
    in_tc_borders: bool,
    in_p_pr: bool,
    in_p_bdr: bool,
    in_num_pr: bool,
    in_r_pr: bool,
    tables: &mut [TableBuild],
    current_para: &mut Option<Paragraph>,
    para_base_run: &mut RunStyle,
    run_style: &mut RunStyle,
    inline_num_id: &mut Option<String>,
    inline_ilvl: &mut Option<u8>,
    style_num_id: &mut Option<String>,
    style_ilvl: &mut Option<u8>,
    section_meta: &mut SectionMeta,
) {
    if in_sect_pr {
        match lname {
            b"pgSz" => {
                if let Some(w) = twips_attr(e, b"w") {
                    section_meta.page_setup.width_pt = w.clamp(200.0, 1400.0);
                }
                if let Some(h) = twips_attr(e, b"h") {
                    section_meta.page_setup.height_pt = h.clamp(200.0, 1800.0);
                }
            }
            b"pgMar" => {
                if let Some(t) = twips_attr(e, b"top") {
                    section_meta.page_setup.margin_top_pt = t.clamp(12.0, 180.0);
                }
                if let Some(b) = twips_attr(e, b"bottom") {
                    section_meta.page_setup.margin_bottom_pt = b.clamp(12.0, 180.0);
                }
                if let Some(l) = twips_attr(e, b"left") {
                    section_meta.page_setup.margin_left_pt = l.clamp(12.0, 180.0);
                }
                if let Some(r) = twips_attr(e, b"right") {
                    section_meta.page_setup.margin_right_pt = r.clamp(12.0, 180.0);
                }
            }
            b"headerReference" => {
                if let Some(id) = attr_val(e, b"id") {
                    let is_def = attr_val(e, b"type").is_none_or(|t| t == "default");
                    if section_meta.header_rel_id.is_none()
                        || (is_def && !section_meta.header_is_default)
                    {
                        section_meta.header_rel_id = Some(id);
                        section_meta.header_is_default = is_def;
                    }
                }
            }
            b"footerReference" => {
                if let Some(id) = attr_val(e, b"id") {
                    let is_def = attr_val(e, b"type").is_none_or(|t| t == "default");
                    if section_meta.footer_rel_id.is_none()
                        || (is_def && !section_meta.footer_is_default)
                    {
                        section_meta.footer_rel_id = Some(id);
                        section_meta.footer_is_default = is_def;
                    }
                }
            }
            _ => {}
        }
        return;
    }

    if in_tc_pr {
        if let Some(cell) = tables.last_mut().and_then(|t| t.current_cell.as_mut()) {
            if in_tc_borders {
                if let Some(side) = parse_border_side(e, theme) {
                    match lname {
                        b"top" => cell.borders.top = Some(side),
                        b"bottom" => cell.borders.bottom = Some(side),
                        b"left" | b"start" => cell.borders.left = Some(side),
                        b"right" | b"end" => cell.borders.right = Some(side),
                        _ => {}
                    }
                }
                return;
            }
            match lname {
                b"gridSpan" => {
                    if let Some(n) = attr_val(e, b"val").and_then(|v| v.parse::<usize>().ok()) {
                        cell.col_span = n.clamp(1, 32);
                    }
                }
                b"vMerge" => {
                    let val = attr_val(e, b"val");
                    if val.as_deref() != Some("restart") {
                        cell.v_merge_continue = true;
                    }
                }
                b"tcW" => {
                    let t = attr_val(e, b"type");
                    if t.is_none() || t.as_deref() == Some("dxa") {
                        if let Some(w) = twips_attr(e, b"w") {
                            cell.width_pt = Some(w.clamp(12.0, 900.0));
                        }
                    }
                }
                b"shd" => {
                    if let Some(rgb) = resolve_shd(e, theme) {
                        cell.shading = Some(rgb);
                    }
                }
                b"vAlign" => {
                    if let Some(val) = attr_val(e, b"val") {
                        cell.valign = match val.as_str() {
                            "center" => CellVAlign::Center,
                            "bottom" => CellVAlign::Bottom,
                            _ => CellVAlign::Top,
                        };
                    }
                }
                _ => {}
            }
        }
        return;
    }

    if in_tbl_pr {
        if let Some(tb) = tables.last_mut() {
            if in_tbl_borders {
                apply_table_border_elem(lname, e, theme, &mut tb.table.borders);
                return;
            }
            if in_tbl_cell_mar {
                match lname {
                    b"left" | b"start" | b"right" | b"end" => {
                        if let Some(pt) = twips_attr(e, b"w") {
                            tb.table.cell_margin_x_pt = pt.clamp(1.0, 24.0);
                        }
                    }
                    b"top" | b"bottom" => {
                        if let Some(pt) = twips_attr(e, b"w") {
                            tb.table.cell_margin_y_pt = pt.clamp(1.0, 20.0);
                        }
                    }
                    _ => {}
                }
                return;
            }
            if lname == b"tblStyle" {
                if let Some(id) = attr_val(e, b"val") {
                    if let Some(st) = styles.styles.get(&id) {
                        tb.table.borders = st.tbl_borders;
                        if let Some(mx) = st.tbl_margin_x {
                            tb.table.cell_margin_x_pt = mx;
                        }
                        if let Some(my) = st.tbl_margin_y {
                            tb.table.cell_margin_y_pt = my;
                        }
                    }
                }
            }
        }
        return;
    }

    if lname == b"gridCol" {
        if let Some(tb) = tables.last_mut() {
            if let Some(w) = twips_attr(e, b"w") {
                tb.table.col_widths_pt.push(w.clamp(12.0, 900.0));
            }
        }
        return;
    }

    if lname == b"tblHeader" {
        if let Some(row) = tables.last_mut().and_then(|t| t.current_row.as_mut()) {
            row.is_header = true;
        }
        return;
    }

    if in_r_pr {
        let patch = parse_run_prop(lname, e, theme);
        patch.apply_to(run_style);
        return;
    }

    if in_p_pr {
        if in_num_pr {
            match lname {
                b"ilvl" => {
                    if let Some(lvl) = attr_val(e, b"val").and_then(|v| v.parse::<u8>().ok()) {
                        *inline_ilvl = Some(lvl.min(8));
                    }
                }
                b"numId" => {
                    if let Some(id) = attr_val(e, b"val") {
                        *inline_num_id = Some(id);
                    }
                }
                _ => {}
            }
            return;
        }
        if in_p_bdr {
            if let (Some(p), Some(side)) = (current_para.as_mut(), parse_border_side(e, theme)) {
                let opt = if side.kind == BorderKind::None {
                    None
                } else {
                    Some(side)
                };
                match lname {
                    b"top" => p.borders.top = opt,
                    b"bottom" => p.borders.bottom = opt,
                    b"left" | b"start" => p.borders.left = opt,
                    b"right" | b"end" => p.borders.right = opt,
                    _ => {}
                }
            }
            return;
        }
        if let Some(p) = current_para.as_mut() {
            if lname == b"pStyle" {
                if let Some(val) = attr_val(e, b"val") {
                    *p = Paragraph {
                        space_after_pt: 6.0,
                        ..Paragraph::default()
                    };
                    *para_base_run = RunStyle::default();
                    styles.doc_para.apply_to(p);
                    styles.doc_run.apply_to(para_base_run);
                    if let Some(resolved) = styles.styles.get(&val) {
                        resolved.para.apply_to(p);
                        resolved.run.apply_to(para_base_run);
                        style_num_id.clone_from(&resolved.para.num_id);
                        *style_ilvl = resolved.para.ilvl;
                    } else if let Some(h) = infer_heading(&val) {
                        p.heading = h;
                        para_base_run.bold = true;
                    }
                }
                return;
            }
            let mut patch = ParaPatch::default();
            if parse_para_prop(lname, e, theme, &mut patch) {
                patch.apply_to(p);
            }
        }
    }
}

fn attach_image(
    img: DocImage,
    run_text: &mut String,
    run_style: &RunStyle,
    current_para: &mut Option<Paragraph>,
    tables: &mut [TableBuild],
    blocks: &mut Vec<DocBlock>,
) {
    if let Some(cell) = tables.last_mut().and_then(|t| t.current_cell.as_mut()) {
        cell.content.push(CellContent::Image(img));
        return;
    }
    if tables.is_empty() {
        flush_run(run_text, run_style, current_para);
        if let Some(p) = current_para.as_mut() {
            if !p.is_empty() {
                let completed = std::mem::replace(
                    p,
                    Paragraph {
                        space_after_pt: 6.0,
                        ..Paragraph::default()
                    },
                );
                blocks.push(DocBlock::Paragraph(completed));
            }
        }
        blocks.push(DocBlock::Image(img));
    }
}

fn parse_theme(xml: &[u8]) -> ThemeColors {
    let mut theme = ThemeColors::default();
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut in_scheme = false;
    let mut slot: Option<String> = None;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let q = e.name();
                let l = local_name(q.as_ref());
                if l == b"clrScheme" {
                    in_scheme = true;
                } else if in_scheme && slot.is_none() {
                    slot = std::str::from_utf8(l).ok().map(|s| s.to_ascii_lowercase());
                } else if let Some(key) = slot.as_ref() {
                    let hex = match l {
                        b"srgbClr" => attr_val(&e, b"val"),
                        b"sysClr" => attr_val(&e, b"lastClr").or_else(|| attr_val(&e, b"val")),
                        _ => None,
                    };
                    if let Some(rgb) = hex.as_deref().and_then(parse_hex_rgb) {
                        theme.colors.insert(key.clone(), rgb);
                    }
                }
            }
            Ok(Event::End(e)) => {
                let q = e.name();
                let l = local_name(q.as_ref());
                if l == b"clrScheme" {
                    in_scheme = false;
                    slot = None;
                } else if in_scheme
                    && slot.as_deref().is_some_and(|s| {
                        s.eq_ignore_ascii_case(std::str::from_utf8(l).unwrap_or(""))
                    })
                {
                    slot = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    theme
}

fn parse_styles(xml: &[u8], theme: &ThemeColors) -> StyleSheet {
    let mut doc_para = ParaPatch::default();
    let mut doc_run = RunPatch {
        size_pt: Some(11.0),
        ..RunPatch::default()
    };
    let mut raw_styles: HashMap<String, RawStyle> = HashMap::new();
    let mut default_para_id: Option<String> = None;

    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut in_doc_defaults = false;
    let mut cur_id: Option<String> = None;
    let mut cur_raw = RawStyle::default();
    let mut in_p_pr = false;
    let mut in_p_bdr = false;
    let mut in_num_pr = false;
    let mut in_r_pr = false;
    let mut in_tbl_pr = false;
    let mut in_tbl_borders = false;
    let mut in_tbl_cell_mar = false;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let q = e.name();
                let l = local_name(q.as_ref());
                match l {
                    b"docDefaults" => in_doc_defaults = true,
                    b"style" => {
                        cur_id = attr_val(&e, b"styleId");
                        let stype = attr_val(&e, b"type").unwrap_or_else(|| "paragraph".into());
                        let is_def = attr_val(&e, b"default")
                            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                        if is_def && stype == "paragraph" && default_para_id.is_none() {
                            default_para_id.clone_from(&cur_id);
                        }
                        cur_raw = RawStyle {
                            style_type: stype,
                            is_default: is_def,
                            ..RawStyle::default()
                        };
                        if let Some(h) = cur_id.as_deref().and_then(infer_heading) {
                            cur_raw.para.heading = Some(h);
                        }
                    }
                    b"pPr" if in_doc_defaults || cur_id.is_some() => in_p_pr = true,
                    b"pBdr" if in_p_pr => in_p_bdr = true,
                    b"numPr" if in_p_pr => in_num_pr = true,
                    b"rPr" if in_doc_defaults || cur_id.is_some() => in_r_pr = true,
                    b"tblPr" if cur_id.is_some() => in_tbl_pr = true,
                    b"tblBorders" if in_tbl_pr => {
                        in_tbl_borders = true;
                        cur_raw.tbl_borders.explicit = true;
                    }
                    b"tblCellMar" if in_tbl_pr => in_tbl_cell_mar = true,
                    _ => apply_style_elem(
                        l,
                        &e,
                        theme,
                        in_doc_defaults,
                        cur_id.is_some(),
                        in_p_pr,
                        in_p_bdr,
                        in_num_pr,
                        in_r_pr,
                        in_tbl_borders,
                        in_tbl_cell_mar,
                        &mut doc_para,
                        &mut doc_run,
                        &mut cur_raw,
                    ),
                }
            }
            Ok(Event::Empty(e)) => {
                let q = e.name();
                let l = local_name(q.as_ref());
                apply_style_elem(
                    l,
                    &e,
                    theme,
                    in_doc_defaults,
                    cur_id.is_some(),
                    in_p_pr,
                    in_p_bdr,
                    in_num_pr,
                    in_r_pr,
                    in_tbl_borders,
                    in_tbl_cell_mar,
                    &mut doc_para,
                    &mut doc_run,
                    &mut cur_raw,
                );
            }
            Ok(Event::End(e)) => {
                let q = e.name();
                match local_name(q.as_ref()) {
                    b"docDefaults" => in_doc_defaults = false,
                    b"pBdr" => in_p_bdr = false,
                    b"numPr" => in_num_pr = false,
                    b"pPr" => {
                        in_p_pr = false;
                        in_p_bdr = false;
                        in_num_pr = false;
                    }
                    b"rPr" => in_r_pr = false,
                    b"tblBorders" => in_tbl_borders = false,
                    b"tblCellMar" => in_tbl_cell_mar = false,
                    b"tblPr" => {
                        in_tbl_pr = false;
                        in_tbl_borders = false;
                        in_tbl_cell_mar = false;
                    }
                    b"style" => {
                        if let Some(id) = cur_id.take() {
                            raw_styles.insert(id, std::mem::take(&mut cur_raw));
                        }
                        in_p_pr = false;
                        in_r_pr = false;
                        in_tbl_pr = false;
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    if default_para_id.is_none() && raw_styles.contains_key("Normal") {
        default_para_id = Some("Normal".into());
    }

    let mut styles = HashMap::with_capacity(raw_styles.len());
    for id in raw_styles.keys() {
        styles.insert(id.clone(), resolve_style_chain(id, &raw_styles));
    }

    StyleSheet {
        doc_para,
        doc_run,
        default_para_id,
        styles,
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_style_elem(
    l: &[u8],
    e: &BytesStart<'_>,
    theme: &ThemeColors,
    in_doc_defaults: bool,
    in_style: bool,
    in_p_pr: bool,
    in_p_bdr: bool,
    in_num_pr: bool,
    in_r_pr: bool,
    in_tbl_borders: bool,
    in_tbl_cell_mar: bool,
    doc_para: &mut ParaPatch,
    doc_run: &mut RunPatch,
    cur: &mut RawStyle,
) {
    if in_doc_defaults {
        if in_r_pr {
            doc_run.merge_from(&parse_run_prop(l, e, theme));
        } else if in_p_pr {
            parse_para_prop(l, e, theme, doc_para);
        }
        return;
    }
    if !in_style {
        return;
    }
    if in_r_pr {
        cur.run.merge_from(&parse_run_prop(l, e, theme));
        return;
    }
    if in_p_pr {
        if in_num_pr {
            match l {
                b"ilvl" => {
                    if let Some(lvl) = attr_val(e, b"val").and_then(|v| v.parse::<u8>().ok()) {
                        cur.para.ilvl = Some(lvl.min(8));
                    }
                }
                b"numId" => {
                    if let Some(id) = attr_val(e, b"val") {
                        cur.para.num_id = Some(id);
                    }
                }
                _ => {}
            }
            return;
        }
        if in_p_bdr {
            if let Some(side) = parse_border_side(e, theme) {
                let opt = if side.kind == BorderKind::None {
                    None
                } else {
                    Some(side)
                };
                match l {
                    b"top" => cur.para.borders.top = opt,
                    b"bottom" => cur.para.borders.bottom = opt,
                    b"left" | b"start" => cur.para.borders.left = opt,
                    b"right" | b"end" => cur.para.borders.right = opt,
                    _ => {}
                }
            }
            return;
        }
        parse_para_prop(l, e, theme, &mut cur.para);
        return;
    }
    if in_tbl_borders {
        apply_table_border_elem(l, e, theme, &mut cur.tbl_borders);
        return;
    }
    if in_tbl_cell_mar {
        match l {
            b"left" | b"start" | b"right" | b"end" => {
                if let Some(pt) = twips_attr(e, b"w") {
                    cur.tbl_margin_x = Some(pt.clamp(1.0, 24.0));
                }
            }
            b"top" | b"bottom" => {
                if let Some(pt) = twips_attr(e, b"w") {
                    cur.tbl_margin_y = Some(pt.clamp(1.0, 20.0));
                }
            }
            _ => {}
        }
        return;
    }
    match l {
        b"name" => {
            if let Some(val) = attr_val(e, b"val") {
                if cur.para.heading.is_none() {
                    cur.para.heading = infer_heading(&val);
                }
                cur.name = Some(val);
            }
        }
        b"basedOn" => cur.based_on = attr_val(e, b"val"),
        _ => {}
    }
}

fn resolve_style_chain(id: &str, raw: &HashMap<String, RawStyle>) -> ResolvedStyle {
    let mut chain = Vec::new();
    let mut cur = Some(id);
    for _ in 0..12 {
        let Some(k) = cur else { break };
        if chain.contains(&k) {
            break;
        }
        if let Some(st) = raw.get(k) {
            chain.push(k);
            cur = st.based_on.as_deref();
        } else {
            break;
        }
    }

    let mut out = ResolvedStyle::default();
    for key in chain.into_iter().rev() {
        if let Some(st) = raw.get(key) {
            out.para.merge_from(&st.para);
            out.run.merge_from(&st.run);
            if st.tbl_borders.explicit {
                out.tbl_borders = st.tbl_borders;
            }
            if st.tbl_margin_x.is_some() {
                out.tbl_margin_x = st.tbl_margin_x;
            }
            if st.tbl_margin_y.is_some() {
                out.tbl_margin_y = st.tbl_margin_y;
            }
            let _ = (&st.style_type, st.is_default, &st.name);
        }
    }
    out
}

fn parse_numbering(xml: &[u8]) -> Numbering {
    let mut numbering = Numbering::default();
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();

    let mut cur_abs_id: Option<String> = None;
    let mut cur_ilvl: Option<u8> = None;
    let mut cur_lvl = NumberLevel::default();
    let mut cur_num_id: Option<String> = None;
    let mut cur_inst = NumInstance::default();
    let mut cur_override_lvl: Option<u8> = None;

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let q = e.name();
                let l = local_name(q.as_ref());
                match l {
                    b"abstractNum" => cur_abs_id = attr_val(&e, b"abstractNumId"),
                    b"lvl" if cur_abs_id.is_some() => {
                        cur_ilvl = attr_val(&e, b"ilvl").and_then(|v| v.parse::<u8>().ok());
                        cur_lvl = NumberLevel::default();
                    }
                    b"num" => {
                        cur_num_id = attr_val(&e, b"numId");
                        cur_inst = NumInstance::default();
                    }
                    b"lvlOverride" if cur_num_id.is_some() => {
                        cur_override_lvl = attr_val(&e, b"ilvl").and_then(|v| v.parse::<u8>().ok());
                    }
                    _ => apply_num_leaf(
                        l,
                        &e,
                        cur_ilvl.is_some(),
                        cur_num_id.is_some(),
                        cur_override_lvl,
                        &mut cur_lvl,
                        &mut cur_inst,
                    ),
                }
            }
            Ok(Event::Empty(e)) => {
                let q = e.name();
                let l = local_name(q.as_ref());
                apply_num_leaf(
                    l,
                    &e,
                    cur_ilvl.is_some(),
                    cur_num_id.is_some(),
                    cur_override_lvl,
                    &mut cur_lvl,
                    &mut cur_inst,
                );
            }
            Ok(Event::End(e)) => {
                let q = e.name();
                match local_name(q.as_ref()) {
                    b"lvl" => {
                        if let (Some(abs_id), Some(ilvl)) = (cur_abs_id.as_ref(), cur_ilvl.take()) {
                            numbering
                                .abstract_nums
                                .entry(abs_id.clone())
                                .or_default()
                                .insert(ilvl.min(8), std::mem::take(&mut cur_lvl));
                        }
                    }
                    b"abstractNum" => cur_abs_id = None,
                    b"lvlOverride" => cur_override_lvl = None,
                    b"num" => {
                        if let Some(id) = cur_num_id.take() {
                            numbering.nums.insert(id, std::mem::take(&mut cur_inst));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    numbering
}

fn apply_num_leaf(
    l: &[u8],
    e: &BytesStart<'_>,
    in_lvl: bool,
    in_num: bool,
    override_lvl: Option<u8>,
    cur_lvl: &mut NumberLevel,
    cur_inst: &mut NumInstance,
) {
    if in_lvl {
        match l {
            b"start" => {
                if let Some(v) = attr_val(e, b"val").and_then(|s| s.parse::<usize>().ok()) {
                    cur_lvl.start = v;
                }
            }
            b"numFmt" => {
                if let Some(v) = attr_val(e, b"val") {
                    cur_lvl.num_fmt = v;
                }
            }
            b"lvlText" => {
                if let Some(v) = attr_val(e, b"val") {
                    cur_lvl.lvl_text = v;
                }
            }
            b"ind" => {
                if let Some(pt) = twips_attr(e, b"left").or_else(|| twips_attr(e, b"start")) {
                    cur_lvl.indent_left_pt = Some(pt.clamp(0.0, 240.0));
                }
                if let Some(fl) = twips_attr(e, b"firstLine") {
                    cur_lvl.first_line_pt = Some(fl.clamp(0.0, 120.0));
                } else if let Some(hg) = twips_attr(e, b"hanging") {
                    cur_lvl.first_line_pt = Some(-hg.clamp(0.0, 120.0));
                }
            }
            _ => {}
        }
    } else if in_num {
        match l {
            b"abstractNumId" => {
                if let Some(v) = attr_val(e, b"val") {
                    cur_inst.abstract_id = v;
                }
            }
            b"startOverride" => {
                if let (Some(ol), Some(v)) = (
                    override_lvl,
                    attr_val(e, b"val").and_then(|s| s.parse::<usize>().ok()),
                ) {
                    cur_inst.start_overrides.insert(ol.min(8), v);
                }
            }
            _ => {}
        }
    }
}

fn parse_para_prop(
    lname: &[u8],
    e: &BytesStart<'_>,
    theme: &ThemeColors,
    dst: &mut ParaPatch,
) -> bool {
    match lname {
        b"outlineLvl" => {
            if let Some(lvl) = attr_val(e, b"val").and_then(|v| v.parse::<u8>().ok()) {
                if lvl <= 5 {
                    dst.heading = Some(lvl + 1);
                }
            }
            true
        }
        b"jc" => {
            if let Some(val) = attr_val(e, b"val") {
                dst.align = Some(match val.as_str() {
                    "center" => Align::Center,
                    "right" | "end" => Align::Right,
                    "both" | "distribute" => Align::Justify,
                    _ => Align::Left,
                });
            }
            true
        }
        b"shd" => {
            if let Some(rgb) = resolve_shd(e, theme) {
                dst.shading = Some(rgb);
            }
            true
        }
        b"spacing" => {
            if let Some(b) = attr_val(e, b"before").and_then(|v| v.parse::<f32>().ok()) {
                dst.space_before_pt = Some((b / 20.0).clamp(0.0, 48.0));
            }
            if let Some(a) = attr_val(e, b"after").and_then(|v| v.parse::<f32>().ok()) {
                dst.space_after_pt = Some((a / 20.0).clamp(0.0, 48.0));
            }
            if let Some(line) = attr_val(e, b"line").and_then(|v| v.parse::<f32>().ok()) {
                let rule = attr_val(e, b"lineRule").unwrap_or_else(|| "auto".into());
                if rule == "auto" {
                    dst.line_spacing = Some((line / 240.0).clamp(0.9, 2.5));
                }
            }
            true
        }
        b"ind" => {
            if let Some(l) = twips_attr(e, b"left").or_else(|| twips_attr(e, b"start")) {
                dst.indent_left_pt = Some(l.clamp(0.0, 240.0));
            }
            if let Some(r) = twips_attr(e, b"right").or_else(|| twips_attr(e, b"end")) {
                dst.indent_right_pt = Some(r.clamp(0.0, 240.0));
            }
            if let Some(fl) = twips_attr(e, b"firstLine") {
                dst.first_line_pt = Some(fl.clamp(0.0, 120.0));
            } else if let Some(hg) = twips_attr(e, b"hanging") {
                dst.first_line_pt = Some(-hg.clamp(0.0, 120.0));
            }
            true
        }
        _ => false,
    }
}

fn parse_run_prop(lname: &[u8], e: &BytesStart<'_>, theme: &ThemeColors) -> RunPatch {
    let mut patch = RunPatch::default();
    let flag = |e: &BytesStart<'_>| -> bool {
        attr_val(e, b"val")
            .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("false") && v != "none")
    };
    match lname {
        b"b" | b"bCs" => patch.bold = Some(flag(e)),
        b"i" | b"iCs" => patch.italic = Some(flag(e)),
        b"u" => patch.underline = Some(flag(e)),
        b"strike" | b"dstrike" => patch.strike = Some(flag(e)),
        b"caps" | b"smallCaps" => patch.caps = Some(flag(e)),
        b"sz" => {
            if let Some(hp) = attr_val(e, b"val").and_then(|v| v.parse::<f32>().ok()) {
                patch.size_pt = Some((hp / 2.0).clamp(6.0, 56.0));
            }
        }
        b"color" => {
            patch.color = resolve_word_color(
                attr_val(e, b"val").as_deref(),
                attr_val(e, b"themeColor").as_deref(),
                attr_val(e, b"themeTint").as_deref(),
                attr_val(e, b"themeShade").as_deref(),
                theme,
            );
        }
        b"highlight" => {
            if let Some(val) = attr_val(e, b"val") {
                patch.highlight = named_highlight(&val);
            }
        }
        b"shd" => {
            patch.highlight = resolve_shd(e, theme);
        }
        _ => {}
    }
    patch
}

fn resolve_shd(e: &BytesStart<'_>, theme: &ThemeColors) -> Option<[u8; 3]> {
    resolve_word_color(
        attr_val(e, b"fill").as_deref(),
        attr_val(e, b"themeFill").as_deref(),
        attr_val(e, b"themeFillTint").as_deref(),
        attr_val(e, b"themeFillShade").as_deref(),
        theme,
    )
}

fn resolve_word_color(
    val: Option<&str>,
    theme_color: Option<&str>,
    tint: Option<&str>,
    shade: Option<&str>,
    theme: &ThemeColors,
) -> Option<[u8; 3]> {
    if let Some(rgb) = val.and_then(parse_hex_rgb) {
        return Some(rgb);
    }
    let name = theme_color?;
    let mut rgb = theme.get(name)?;
    if let Some(t) = tint.and_then(|s| u8::from_str_radix(s.trim(), 16).ok()) {
        let f = f32::from(t) / 255.0;
        rgb = rgb.map(|c| {
            (f32::from(c) * f + 255.0 * (1.0 - f))
                .round()
                .clamp(0.0, 255.0) as u8
        });
    }
    if let Some(sh) = shade.and_then(|s| u8::from_str_radix(s.trim(), 16).ok()) {
        let f = f32::from(sh) / 255.0;
        rgb = rgb.map(|c| (f32::from(c) * f).round().clamp(0.0, 255.0) as u8);
    }
    Some(rgb)
}

fn parse_border_side(e: &BytesStart<'_>, theme: &ThemeColors) -> Option<BorderSide> {
    let val = attr_val(e, b"val")?;
    let lower = val.to_ascii_lowercase();
    let kind = match lower.as_str() {
        "none" | "nil" => BorderKind::None,
        "double" => BorderKind::Double,
        "dashed" | "dotted" | "dashdot" => BorderKind::Dashed,
        "thick" => BorderKind::Thick,
        _ => BorderKind::Single,
    };
    let width_pt = if kind == BorderKind::None {
        0.0
    } else {
        attr_val(e, b"sz")
            .and_then(|v| v.parse::<f32>().ok())
            .map(|eighth| (eighth / 8.0).clamp(0.5, 4.0))
            .unwrap_or(0.75)
    };
    let color = resolve_word_color(
        attr_val(e, b"color").as_deref(),
        attr_val(e, b"themeColor").as_deref(),
        attr_val(e, b"themeTint").as_deref(),
        attr_val(e, b"themeShade").as_deref(),
        theme,
    );
    Some(BorderSide {
        kind,
        width_pt,
        color,
    })
}

fn apply_table_border_elem(
    lname: &[u8],
    e: &BytesStart<'_>,
    theme: &ThemeColors,
    borders: &mut TableBorders,
) {
    let Some(side) = parse_border_side(e, theme) else {
        return;
    };
    borders.explicit = true;
    match lname {
        b"top" => borders.top = Some(side),
        b"bottom" => borders.bottom = Some(side),
        b"left" | b"start" => borders.left = Some(side),
        b"right" | b"end" => borders.right = Some(side),
        b"insideH" => borders.inside_h = Some(side),
        b"insideV" => borders.inside_v = Some(side),
        _ => {}
    }
}

fn parse_extent(e: &BytesStart<'_>) -> Option<(Option<f32>, Option<f32>)> {
    let cx = attr_val(e, b"cx")
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|&v| v > 0.0)
        .map(|emu| (emu / 12_700.0).clamp(12.0, 900.0));
    let cy = attr_val(e, b"cy")
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|&v| v > 0.0)
        .map(|emu| (emu / 12_700.0).clamp(12.0, 1200.0));
    if cx.is_some() || cy.is_some() {
        Some((cx, cy))
    } else {
        None
    }
}

fn extract_hf_paragraphs(xml: &[u8], theme: &ThemeColors, styles: &StyleSheet) -> Vec<Paragraph> {
    let mut out = Vec::new();
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut skip_depth = 0usize;
    let mut cur_para: Option<Paragraph> = None;
    let mut base_run = RunStyle::default();
    let mut run_style = RunStyle::default();
    let mut in_p_pr = false;
    let mut in_r = false;
    let mut in_r_pr = false;
    let mut in_t = false;
    let mut text = String::new();

    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                if skip_depth > 0 {
                    skip_depth += 1;
                    continue;
                }
                let q = e.name();
                let l = local_name(q.as_ref());
                if matches!(l, b"Fallback" | b"del" | b"instrText" | b"fldData") {
                    skip_depth = 1;
                    continue;
                }
                match l {
                    b"p" => {
                        let (mut p, br, _, _) = new_paragraph(styles);
                        p.space_before_pt = 0.0;
                        p.space_after_pt = 1.0;
                        cur_para = Some(p);
                        base_run = br;
                    }
                    b"pPr" if cur_para.is_some() => in_p_pr = true,
                    b"r" if cur_para.is_some() => {
                        in_r = true;
                        run_style = base_run.clone();
                        text.clear();
                    }
                    b"rPr" if in_r => in_r_pr = true,
                    b"t" if in_r => in_t = true,
                    _ if in_r_pr => parse_run_prop(l, &e, theme).apply_to(&mut run_style),
                    _ if in_p_pr => {
                        if let Some(p) = cur_para.as_mut() {
                            let mut patch = ParaPatch::default();
                            if parse_para_prop(l, &e, theme, &mut patch) {
                                patch.apply_to(p);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                if skip_depth > 0 {
                    continue;
                }
                let q = e.name();
                let l = local_name(q.as_ref());
                if in_r && l == b"tab" {
                    text.push_str("    ");
                } else if in_r_pr {
                    parse_run_prop(l, &e, theme).apply_to(&mut run_style);
                } else if in_p_pr {
                    if let Some(p) = cur_para.as_mut() {
                        let mut patch = ParaPatch::default();
                        if parse_para_prop(l, &e, theme, &mut patch) {
                            patch.apply_to(p);
                        }
                    }
                }
            }
            Ok(Event::Text(e)) if in_t && skip_depth == 0 => {
                if let Ok(t) = e.unescape() {
                    text.push_str(&t);
                }
            }
            Ok(Event::End(e)) => {
                if skip_depth > 0 {
                    skip_depth -= 1;
                    continue;
                }
                let q = e.name();
                match local_name(q.as_ref()) {
                    b"t" => in_t = false,
                    b"rPr" => in_r_pr = false,
                    b"r" => {
                        flush_run(&mut text, &run_style, &mut cur_para);
                        in_r = false;
                        in_r_pr = false;
                        in_t = false;
                    }
                    b"pPr" => in_p_pr = false,
                    b"p" => {
                        if let Some(p) = cur_para.take() {
                            if !p.is_empty() {
                                out.push(p);
                                if out.len() >= 6 {
                                    break;
                                }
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

fn render_lvl_text(
    template: &str,
    levels: Option<&HashMap<u8, NumberLevel>>,
    state: &[Option<usize>; 9],
) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            if let Some(&next) = chars.peek() {
                if let Some(d) = next.to_digit(10) {
                    if (1..=9).contains(&d) {
                        chars.next();
                        let idx = (d - 1) as usize;
                        let def = levels.and_then(|m| m.get(&(idx as u8)));
                        let val = state
                            .get(idx)
                            .and_then(|v| *v)
                            .unwrap_or_else(|| def.map(|l| l.start).unwrap_or(1));
                        let fmt = def.map(|l| l.num_fmt.as_str()).unwrap_or("decimal");
                        out.push_str(&format_counter(val, fmt));
                        continue;
                    }
                }
            }
        }
        out.push(c);
    }
    if out.trim().is_empty() {
        "•".into()
    } else {
        out
    }
}

fn format_counter(val: usize, num_fmt: &str) -> String {
    match num_fmt {
        "lowerLetter" => alpha_counter(val, false),
        "upperLetter" => alpha_counter(val, true),
        "lowerRoman" => roman_counter(val, false),
        "upperRoman" => roman_counter(val, true),
        _ => val.to_string(),
    }
}

fn alpha_counter(val: usize, upper: bool) -> String {
    let base = if upper { b'A' } else { b'a' };
    let idx = val.saturating_sub(1);
    let ch = (base + (idx % 26) as u8) as char;
    let repeat = idx / 26 + 1;
    std::iter::repeat_n(ch, repeat.min(4)).collect()
}

fn roman_counter(mut val: usize, upper: bool) -> String {
    if val == 0 || val > 3999 {
        return val.to_string();
    }
    const TABLE: &[(usize, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for &(n, sym) in TABLE {
        while val >= n {
            out.push_str(sym);
            val -= n;
        }
    }
    if upper {
        out
    } else {
        out.to_ascii_lowercase()
    }
}

fn normalize_bullet(raw: &str, lvl: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return if lvl == 0 { "•" } else { "◦" }.into();
    }
    match trimmed {
        "\u{F0B7}" | "\u{F06E}" | "\u{F09F}" => "•".into(),
        "\u{F0A7}" | "\u{F0A8}" => "▪".into(),
        "\u{F0D8}" | "\u{F076}" => "▸".into(),
        "\u{F0FC}" => "✓".into(),
        "o" => "◦".into(),
        s if s.chars().any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c)) => {
            if lvl == 0 {
                "•".into()
            } else {
                "◦".into()
            }
        }
        other => other.to_owned(),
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
        "darkblue" => Some([30, 58, 138]),
        "darkcyan" => Some([22, 78, 99]),
        "darkgreen" => Some([20, 83, 45]),
        "darkmagenta" => Some([112, 26, 117]),
        "darkred" => Some([127, 29, 29]),
        "darkyellow" => Some([113, 63, 18]),
        "darkgray" => Some([107, 114, 128]),
        "lightgray" => Some([229, 231, 235]),
        "black" => Some([0, 0, 0]),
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
                        } else if let Some(s) = target.strip_prefix("../") {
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
    dims: Option<(Option<f32>, Option<f32>)>,
    rels: &HashMap<String, String>,
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    limits: &Limits,
    inflated: &mut u64,
    images_left: &mut usize,
) -> Option<DocImage> {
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
    let (width_pt, height_pt) = dims.unwrap_or((None, None));
    Some(DocImage {
        name,
        bytes,
        width_pt,
        height_pt,
    })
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

fn twips_attr(e: &BytesStart<'_>, wanted_local: &[u8]) -> Option<f32> {
    attr_val(e, wanted_local)
        .and_then(|v| v.parse::<f32>().ok())
        .map(|tw| tw / 20.0)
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
#[allow(clippy::unwrap_used, clippy::panic)]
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

    #[test]
    fn parses_ecma376_theme_inheritance_numbering_alternate_and_tables() {
        let bytes = make_zip(&[
            (
                "word/theme/theme1.xml",
                br#"<a:theme><a:themeElements><a:clrScheme name="Custom">
                  <a:accent1><a:srgbClr val="112233"/></a:accent1>
                </a:clrScheme></a:themeElements></a:theme>"#,
            ),
            (
                "word/styles.xml",
                br#"<w:styles>
                  <w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults>
                  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
                    <w:rPr><w:color w:val="202020"/></w:rPr>
                  </w:style>
                  <w:style w:type="paragraph" w:styleId="TitleBase">
                    <w:basedOn w:val="Normal"/>
                    <w:rPr><w:b/><w:sz w:val="40"/></w:rPr>
                  </w:style>
                  <w:style w:type="paragraph" w:styleId="Heading1">
                    <w:basedOn w:val="TitleBase"/>
                    <w:pPr><w:outlineLvl w:val="0"/></w:pPr>
                    <w:rPr><w:color w:themeColor="accent1"/></w:rPr>
                  </w:style>
                </w:styles>"#,
            ),
            (
                "word/numbering.xml",
                br#"<w:numbering>
                  <w:abstractNum w:abstractNumId="1">
                    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
                    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1.%2)"/></w:lvl>
                  </w:abstractNum>
                  <w:num w:numId="9"><w:abstractNumId w:val="1"/></w:num>
                </w:numbering>"#,
            ),
            (
                "word/_rels/document.xml.rels",
                br#"<Relationships>
                  <Relationship Id="rHdr1" Target="header1.xml"/>
                </Relationships>"#,
            ),
            (
                "word/header1.xml",
                br#"<w:hdr><w:p><w:r><w:t>Confidential</w:t></w:r></w:p></w:hdr>"#,
            ),
            (
                "word/document.xml",
                br#"<w:document><w:body>
                  <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Main Title</w:t></w:r></w:p>
                  <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="9"/></w:numPr></w:pPr><w:r><w:t>Item One</w:t></w:r></w:p>
                  <w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="9"/></w:numPr></w:pPr><w:r><w:t>Sub Item</w:t></w:r></w:p>
                  <mc:AlternateContent>
                    <mc:Choice><w:p><w:r><w:t>Modern Choice</w:t></w:r></w:p></mc:Choice>
                    <mc:Fallback><w:p><w:r><w:t>Duplicate Fallback</w:t></w:r></w:p></mc:Fallback>
                  </mc:AlternateContent>
                  <w:tbl>
                    <w:tblPr><w:tblBorders><w:top w:val="none"/><w:bottom w:val="none"/><w:left w:val="none"/><w:right w:val="none"/><w:insideH w:val="none"/><w:insideV w:val="none"/></w:tblBorders></w:tblPr>
                    <w:tblGrid><w:gridCol w:w="2880"/><w:gridCol w:w="5760"/></w:tblGrid>
                    <w:tr>
                      <w:tc><w:p><w:r><w:t>Left</w:t></w:r></w:p></w:tc>
                      <w:tc><w:p><w:r><w:t>Right</w:t></w:r></w:p></w:tc>
                    </w:tr>
                  </w:tbl>
                  <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/><w:headerReference w:type="default" r:id="rHdr1"/></w:sectPr>
                </w:body></w:document>"#,
            ),
        ]);

        let doc = parse(&bytes, &Limits::default()).unwrap();
        assert_eq!(doc.default_size_pt, 12.0);
        assert_eq!(doc.header.len(), 1);
        assert!((doc.page_setup.width_pt - 595.3).abs() < 0.2);

        let Some(DocBlock::Paragraph(h1)) = doc.blocks.first() else {
            panic!("expected heading");
        };
        assert_eq!(h1.heading, 1);
        assert!(h1.runs.first().unwrap().style.bold);
        assert_eq!(h1.runs.first().unwrap().style.size_pt, Some(20.0));
        assert_eq!(
            h1.runs.first().unwrap().style.color,
            Some([0x11, 0x22, 0x33])
        );

        let Some(DocBlock::Paragraph(n1)) = doc.blocks.get(1) else {
            panic!("expected item 1");
        };
        assert_eq!(n1.list_marker.as_deref(), Some("1."));
        let Some(DocBlock::Paragraph(n2)) = doc.blocks.get(2) else {
            panic!("expected sub item");
        };
        assert_eq!(n2.list_marker.as_deref(), Some("1.a)"));

        assert!(matches!(
            doc.blocks.get(3),
            Some(DocBlock::Paragraph(p)) if p.runs.first().unwrap().text == "Modern Choice"
        ));

        let Some(DocBlock::Table(t)) = doc.blocks.get(4) else {
            panic!("expected table");
        };
        assert!(t.borders.explicit);
        assert_eq!(t.col_widths_pt, vec![144.0, 288.0]);
    }
}
