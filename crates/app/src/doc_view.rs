//! Microsoft Word-grade document viewer for DOCX and ODT:
//! - Page proportions and scaled margins from `<w:sectPr>`
//! - Running document headers & footers with subtle hairlines
//! - Paragraph indents (`indent_left`, `first_line`, hanging lists), line spacing,
//!   paragraph borders (horizontal rules, quote bars), and `allCaps`
//! - Measured unified-height tables (`tblGrid` widths, `tblBorders`/`tcBorders`,
//!   `vMerge`, vertical alignment, inline cell images)
//! - Aspect-fit embedded images honoring `<wp:extent>` and 60 fps zoom

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{
    self, pos2, vec2, Color32, ColorImage, CornerRadius, FontFamily, FontId, Galley, Margin, Pos2,
    Rect, RichText, Sense, Stroke, TextFormat, TextureHandle, TextureOptions,
};
use engine::BannerKind;
use fmt_doc::{
    Align, BorderKind, BorderSide, CellContent, CellVAlign, DocBlock, DocImage, Paragraph,
    RichDocument, Table,
};
use ui_kit::{medium_family, semibold_family, widgets, Palette, Radius, Spacing, TypeScale};

pub type DocImageCache = HashMap<u64, Option<(TextureHandle, [f32; 2])>>;

const PAPER_BG: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const PAPER_INK: Color32 = Color32::from_rgb(0x17, 0x17, 0x17);
const PAPER_MUTED: Color32 = Color32::from_rgb(0x6B, 0x72, 0x80);
const TABLE_BORDER: Color32 = Color32::from_rgb(0xD1, 0xD5, 0xDB);
const TABLE_HEADER_BG: Color32 = Color32::from_rgb(0xF3, 0xF4, 0xF6);
const HF_RULE: Color32 = Color32::from_rgb(0xE5, 0xE7, 0xEB);

#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    doc: &RichDocument,
    banner: Option<BannerKind>,
    zoom: f32,
    image_cache: &mut DocImageCache,
    bottom_inset: f32,
    palette: Palette,
) {
    let z = zoom.clamp(0.6, 2.5);

    egui::ScrollArea::vertical()
        .id_salt("rich_doc_scroll")
        .show(ui, |ui| {
            let avail_w = ui.available_width();
            let page_w = (avail_w - Spacing::LG * 2.0).clamp(240.0, 760.0);
            let side = ((avail_w - page_w) * 0.5).max(Spacing::MD);

            let ps = &doc.page_setup;
            let page_scale = page_w / ps.width_pt.max(300.0);
            let pad_zoom = z.clamp(0.75, 1.25);
            let pad_l = (ps.margin_left_pt * page_scale * pad_zoom).clamp(16.0, 56.0);
            let pad_r = (ps.margin_right_pt * page_scale * pad_zoom).clamp(16.0, 56.0);
            let pad_t = (ps.margin_top_pt * page_scale * pad_zoom).clamp(16.0, 52.0);
            let pad_b = (ps.margin_bottom_pt * page_scale * pad_zoom).clamp(16.0, 52.0);
            let content_w = (page_w - pad_l - pad_r).max(160.0);

            egui::Frame::NONE
                .inner_margin(Margin {
                    left: side as i8,
                    right: side as i8,
                    top: Spacing::LG as i8,
                    bottom: (bottom_inset + Spacing::XXL) as i8,
                })
                .show(ui, |ui| {
                    ui.set_width(page_w);

                    if let Some(kind) = banner {
                        let msg = match kind {
                            BannerKind::Partial => strings::BANNER_PARTIAL,
                            BannerKind::Truncated => strings::BANNER_TRUNCATED,
                            BannerKind::Rough => strings::BANNER_ROUGH,
                            BannerKind::PlainTextPreview => strings::BANNER_PLAIN_PREVIEW,
                        };
                        widgets::notice_banner(ui, msg, palette);
                        ui.add_space(Spacing::MD);
                    }

                    let pages = split_pages(&doc.blocks);
                    for (page_idx, page_blocks) in pages.into_iter().enumerate() {
                        if page_idx > 0 {
                            ui.add_space(Spacing::LG);
                        }
                        egui::Frame::NONE
                            .fill(PAPER_BG)
                            .stroke(Stroke::new(1.0_f32, palette.hairline))
                            .corner_radius(CornerRadius::same(Radius::CONTROL as u8))
                            .shadow(palette.paper_shadow())
                            .inner_margin(Margin {
                                left: pad_l.round() as i8,
                                right: pad_r.round() as i8,
                                top: pad_t.round() as i8,
                                bottom: pad_b.round() as i8,
                            })
                            .show(ui, |ui| {
                                ui.set_width(content_w);

                                if !doc.header.is_empty() {
                                    render_hf_strip(ui, &doc.header, content_w, z, true);
                                }

                                for (global_idx, block) in page_blocks {
                                    render_block(
                                        ctx,
                                        ui,
                                        global_idx,
                                        block,
                                        content_w,
                                        doc.default_size_pt,
                                        z,
                                        image_cache,
                                    );
                                }

                                if !doc.footer.is_empty() {
                                    render_hf_strip(ui, &doc.footer, content_w, z, false);
                                }
                            });
                    }
                });
        });
}

fn split_pages(blocks: &[DocBlock]) -> Vec<Vec<(usize, &DocBlock)>> {
    let mut pages: Vec<Vec<(usize, &DocBlock)>> = Vec::new();
    let mut current = Vec::new();
    for (idx, block) in blocks.iter().enumerate() {
        if matches!(block, DocBlock::PageBreak) {
            if !current.is_empty() {
                pages.push(std::mem::take(&mut current));
            }
        } else {
            current.push((idx, block));
        }
    }
    if !current.is_empty() {
        pages.push(current);
    }
    pages
}

fn render_hf_strip(
    ui: &mut egui::Ui,
    paras: &[Paragraph],
    content_w: f32,
    z: f32,
    is_header: bool,
) {
    if !is_header {
        ui.add_space(8.0 * z);
        paint_hairline(ui, content_w, HF_RULE);
        ui.add_space(4.0 * z);
    }
    for p in paras {
        let mut job = build_paragraph_job(p, 9.5, z, false, content_w, Some(PAPER_MUTED));
        job.wrap.max_width = content_w;
        ui.add(egui::Label::new(job).wrap());
    }
    if is_header {
        ui.add_space(4.0 * z);
        paint_hairline(ui, content_w, HF_RULE);
        ui.add_space(8.0 * z);
    }
}

fn paint_hairline(ui: &mut egui::Ui, w: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.left(), rect.center().y),
            pos2(rect.right(), rect.center().y),
        ],
        Stroke::new(0.75_f32, color),
    );
}

#[allow(clippy::too_many_arguments)]
fn render_block(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    idx: usize,
    block: &DocBlock,
    content_w: f32,
    default_pt: f32,
    z: f32,
    image_cache: &mut DocImageCache,
) {
    match block {
        DocBlock::Paragraph(p) => render_paragraph(ui, p, content_w, default_pt, z),
        DocBlock::Table(tbl) => {
            ui.add_space(Spacing::SM * z);
            render_table(ctx, ui, idx, tbl, content_w, default_pt, z, image_cache);
            ui.add_space(Spacing::MD * z);
        }
        DocBlock::Image(img) => {
            ui.add_space(Spacing::SM * z);
            render_top_image(ctx, ui, idx, img, content_w, z, image_cache);
            ui.add_space(Spacing::SM * z);
        }
        DocBlock::PageBreak => {}
    }
}

fn render_top_image(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    block_idx: usize,
    img: &DocImage,
    content_w: f32,
    z: f32,
    image_cache: &mut DocImageCache,
) {
    let key = (block_idx as u64) << 24;
    let entry = image_cache
        .entry(key)
        .or_insert_with(|| decode_image(ctx, key, &img.bytes));

    if let Some((tex, [iw, ih])) = entry {
        let [draw_w, draw_h] = fit_image_size(img, [*iw, *ih], content_w, 560.0 * z, z);
        ui.vertical_centered(|ui| {
            ui.image((tex.id(), vec2(draw_w, draw_h)));
        });
    } else {
        ui.label(
            RichText::new(format!("Image: {}", img.name))
                .font(TypeScale::mono_meta())
                .color(PAPER_MUTED),
        );
    }
}

fn fit_image_size(img: &DocImage, tex_px: [f32; 2], max_w: f32, max_h: f32, z: f32) -> [f32; 2] {
    let aspect = (tex_px[1] / tex_px[0].max(1.0)).clamp(0.1, 4.0);
    let desired_w = img
        .width_pt
        .map(|w_pt| w_pt * 1.15 * z)
        .unwrap_or(tex_px[0] * z);
    let mut w = desired_w.min(max_w).max(24.0);
    let mut h = img
        .height_pt
        .map(|h_pt| h_pt * 1.15 * z * (w / desired_w.max(1.0)))
        .unwrap_or(w * aspect);
    if h > max_h {
        let ratio = max_h / h.max(1.0);
        h = max_h;
        w = (w * ratio).max(24.0);
    }
    [w, h]
}

fn render_paragraph(ui: &mut egui::Ui, p: &Paragraph, max_w: f32, default_pt: f32, z: f32) {
    let base_before = if p.heading > 0 {
        p.space_before_pt.max(8.0)
    } else {
        p.space_before_pt
    };
    if base_before > 0.5 {
        ui.add_space((base_before * z).min(30.0));
    }

    let left_indent = (p.indent_left_pt * 0.85 * z).min((max_w * 0.4).max(0.0));
    let right_indent = (p.indent_right_pt * 0.85 * z).min((max_w * 0.3).max(0.0));
    let text_w = (max_w - left_indent - right_indent).max(60.0);

    let has_box = p.shading.is_some()
        || p.borders.top.is_some()
        || p.borders.bottom.is_some()
        || p.borders.left.is_some()
        || p.borders.right.is_some();

    let pad_x = if has_box { 8.0 * z } else { 0.0 };
    let pad_y = if p.shading.is_some() {
        5.0 * z
    } else {
        2.0 * z
    };

    let mut job = build_paragraph_job(
        p,
        default_pt,
        z,
        false,
        (text_w - pad_x * 2.0).max(40.0),
        None,
    );
    job.wrap.max_width = (text_w - pad_x * 2.0).max(40.0);
    let galley = ui.painter().layout_job(job);

    let marker_galley = p.list_marker.as_ref().map(|m| {
        let font = FontId::new((default_pt * 1.15 * z).clamp(9.5, 24.0), medium_family());
        ui.painter().layout_no_wrap(m.clone(), font, PAPER_MUTED)
    });

    let total_h = galley.size().y + pad_y * 2.0;
    let total_w = (max_w - right_indent).max(60.0);
    let (block_rect, _) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::hover());

    let painter = ui.painter();
    let content_rect = Rect::from_min_max(
        pos2(block_rect.left() + left_indent, block_rect.top()),
        pos2(block_rect.right(), block_rect.bottom()),
    );

    if let Some([r, g, b]) = p.shading {
        painter.rect_filled(
            content_rect,
            CornerRadius::same(3),
            Color32::from_rgb(r, g, b),
        );
    }

    if let Some(m_galley) = marker_galley {
        let hanging = if p.first_line_pt < 0.0 {
            (-p.first_line_pt * 0.85 * z).clamp(14.0, 26.0)
        } else {
            16.0 * z
        };
        let mx = (content_rect.left() + pad_x - hanging).max(block_rect.left());
        painter.galley(
            pos2(mx, content_rect.top() + pad_y),
            m_galley,
            Color32::TRANSPARENT,
        );
    }

    let text_x = match p.align {
        Align::Center => (content_rect.left()
            + pad_x
            + (content_rect.width() - pad_x * 2.0 - galley.size().x) * 0.5)
            .max(content_rect.left() + pad_x),
        Align::Right => {
            (content_rect.right() - pad_x - galley.size().x).max(content_rect.left() + pad_x)
        }
        Align::Left | Align::Justify => content_rect.left() + pad_x,
    };
    painter.galley(
        pos2(text_x, content_rect.top() + pad_y),
        galley,
        Color32::TRANSPARENT,
    );

    if let Some(side) = p.borders.top {
        draw_doc_border(
            painter,
            content_rect.left(),
            content_rect.top(),
            content_rect.right(),
            content_rect.top(),
            side,
            z,
        );
    }
    if let Some(side) = p.borders.bottom {
        draw_doc_border(
            painter,
            content_rect.left(),
            content_rect.bottom(),
            content_rect.right(),
            content_rect.bottom(),
            side,
            z,
        );
    }
    if let Some(side) = p.borders.left {
        draw_doc_border(
            painter,
            content_rect.left(),
            content_rect.top(),
            content_rect.left(),
            content_rect.bottom(),
            side,
            z,
        );
    }
    if let Some(side) = p.borders.right {
        draw_doc_border(
            painter,
            content_rect.right(),
            content_rect.top(),
            content_rect.right(),
            content_rect.bottom(),
            side,
            z,
        );
    }

    let after = p.space_after_pt.max(4.0);
    ui.add_space((after * z).min(24.0));
}

fn build_paragraph_job(
    p: &Paragraph,
    default_pt: f32,
    z: f32,
    in_table: bool,
    wrap_w: f32,
    override_color: Option<Color32>,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_w.max(24.0);
    job.halign = match p.align {
        Align::Center => egui::Align::Center,
        Align::Right => egui::Align::Max,
        Align::Left | Align::Justify => egui::Align::Min,
    };

    let heading_pt = match p.heading {
        1 => Some(20.0),
        2 => Some(16.5),
        3 => Some(14.0),
        4..=6 => Some(12.5),
        _ => None,
    };
    let fallback_pt = if in_table {
        default_pt.min(10.5)
    } else {
        default_pt
    };

    let first_indent = if p.list_marker.is_none() && p.first_line_pt > 0.0 {
        (p.first_line_pt * 0.85 * z).clamp(0.0, 36.0)
    } else {
        0.0
    };

    let mut is_first = true;
    for run in &p.runs {
        if run.text.is_empty() {
            continue;
        }
        let pt = run.style.size_pt.or(heading_pt).unwrap_or(fallback_pt) * 1.16;
        let px = (pt * z).clamp(8.5, 44.0);
        let family = if p.heading > 0 || run.style.bold {
            semibold_family()
        } else {
            FontFamily::Proportional
        };
        let color = override_color.unwrap_or_else(|| {
            run.style
                .color
                .map(|[r, g, b]| Color32::from_rgb(r, g, b))
                .unwrap_or(PAPER_INK)
        });

        let line_mult = p
            .line_spacing
            .unwrap_or_else(|| if p.heading > 0 { 1.22 } else { 1.4 });
        let mut fmt = TextFormat {
            font_id: FontId::new(px, family),
            color,
            italics: run.style.italic,
            line_height: Some(px * line_mult),
            ..TextFormat::default()
        };
        if run.style.underline {
            fmt.underline = Stroke::new(1.0_f32, color);
        }
        if run.style.strike {
            fmt.strikethrough = Stroke::new(1.0_f32, color);
        }
        if let Some([r, g, b]) = run.style.highlight {
            fmt.background = Color32::from_rgb(r, g, b);
        }

        let leading = if is_first {
            is_first = false;
            first_indent
        } else {
            0.0
        };
        if run.style.caps {
            job.append(&run.text.to_uppercase(), leading, fmt);
        } else {
            job.append(&run.text, leading, fmt);
        }
    }
    job
}

enum MeasuredCellItem {
    Galley {
        galley: Arc<Galley>,
        align: Align,
        gap_after: f32,
    },
    Image {
        tex: TextureHandle,
        size: [f32; 2],
        gap_after: f32,
    },
    Placeholder(String, f32),
}

struct MeasuredCell {
    col_start: usize,
    col_span: usize,
    rect_w: f32,
    v_merge_continue: bool,
    valign: CellVAlign,
    shading: Option<[u8; 3]>,
    borders: fmt_doc::BoxBorders,
    items: Vec<MeasuredCellItem>,
    content_h: f32,
}

#[allow(clippy::too_many_arguments)]
fn render_table(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    block_idx: usize,
    tbl: &Table,
    max_w: f32,
    default_pt: f32,
    z: f32,
    image_cache: &mut DocImageCache,
) {
    let cols = tbl.col_count.max(1);
    let col_widths = resolve_table_col_widths(tbl, cols, max_w, z);
    let mut col_x = Vec::with_capacity(cols + 1);
    let mut acc = 0.0_f32;
    col_x.push(0.0);
    for w in &col_widths {
        acc += *w;
        col_x.push(acc);
    }
    let table_w = acc.max(48.0);
    let mx = (tbl.cell_margin_x_pt * z).clamp(4.0, 12.0);
    let my = (tbl.cell_margin_y_pt * z).clamp(3.0, 10.0);

    let painter = ui.painter().clone();
    let row_count = tbl.rows.len();
    let mut img_sub_idx = 0usize;

    let mut measured_rows: Vec<(bool, f32, Vec<MeasuredCell>)> = Vec::with_capacity(row_count);
    for row in &tbl.rows {
        let mut col_cursor = 0usize;
        let mut row_cells = Vec::with_capacity(row.cells.len());
        let mut max_cell_h = 20.0 * z;

        for cell in &row.cells {
            let span = cell.col_span.max(1);
            let start_c = col_cursor.min(cols.saturating_sub(1));
            let end_c = (col_cursor + span).min(cols);
            col_cursor += span;

            let x0 = col_x.get(start_c).copied().unwrap_or(0.0);
            let x1 = col_x.get(end_c).copied().unwrap_or(x0 + 48.0);
            let cell_w = (x1 - x0).max(24.0);
            let inner_w = (cell_w - mx * 2.0).max(16.0);

            let mut items = Vec::new();
            let mut content_h = 0.0_f32;

            for item in &cell.content {
                match item {
                    CellContent::Paragraph(p) => {
                        let job = build_paragraph_job(p, default_pt, z, true, inner_w, None);
                        let galley = painter.layout_job(job);
                        let h = galley.size().y;
                        let gap = (p.space_after_pt * 0.5 * z).clamp(0.0, 6.0);
                        content_h += h + gap;
                        items.push(MeasuredCellItem::Galley {
                            galley,
                            align: p.align,
                            gap_after: gap,
                        });
                    }
                    CellContent::Image(img) => {
                        img_sub_idx += 1;
                        let key = ((block_idx as u64) << 24) | (img_sub_idx as u64);
                        let entry = image_cache
                            .entry(key)
                            .or_insert_with(|| decode_image(ctx, key, &img.bytes));
                        if let Some((tex, [iw, ih])) = entry {
                            let size = fit_image_size(img, [*iw, *ih], inner_w, 260.0 * z, z);
                            let gap = 4.0 * z;
                            content_h += size[1] + gap;
                            items.push(MeasuredCellItem::Image {
                                tex: tex.clone(),
                                size,
                                gap_after: gap,
                            });
                        } else {
                            let h = 14.0 * z;
                            content_h += h;
                            items.push(MeasuredCellItem::Placeholder(img.name.clone(), h));
                        }
                    }
                }
            }

            let needed = content_h + my * 2.0;
            if needed > max_cell_h {
                max_cell_h = needed;
            }

            row_cells.push(MeasuredCell {
                col_start: start_c,
                col_span: end_c.saturating_sub(start_c).max(1),
                rect_w: cell_w,
                v_merge_continue: cell.v_merge_continue,
                valign: cell.valign,
                shading: cell.shading,
                borders: cell.borders,
                items,
                content_h,
            });
        }
        measured_rows.push((row.is_header, max_cell_h, row_cells));
    }

    egui::ScrollArea::horizontal()
        .id_salt(("doc_tbl", block_idx, row_count, cols))
        .show(ui, |ui| {
            let total_h: f32 = measured_rows.iter().map(|(_, h, _)| *h).sum();
            let (tbl_rect, _) = ui.allocate_exact_size(vec2(table_w, total_h), Sense::hover());
            let tbl_painter = ui.painter();

            let default_border = if tbl.borders.explicit {
                None
            } else {
                Some(BorderSide {
                    kind: BorderKind::Single,
                    width_pt: 0.75,
                    color: None,
                })
            };

            let mut cur_y = tbl_rect.top();
            for (r_idx, (is_header, row_h, cells)) in measured_rows.into_iter().enumerate() {
                for cell in cells {
                    let x0 = tbl_rect.left() + col_x.get(cell.col_start).copied().unwrap_or(0.0);
                    let cell_rect = Rect::from_min_size(pos2(x0, cur_y), vec2(cell.rect_w, row_h));

                    let bg = cell
                        .shading
                        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
                        .or_else(|| {
                            if (is_header || r_idx == 0) && !tbl.borders.explicit {
                                Some(TABLE_HEADER_BG)
                            } else {
                                None
                            }
                        });
                    if let Some(fill) = bg {
                        tbl_painter.rect_filled(cell_rect, 0.0, fill);
                    }

                    // Per-edge borders obeying ECMA-376 cell -> table -> default precedence.
                    let top_b = if cell.v_merge_continue {
                        None
                    } else {
                        cell.borders
                            .top
                            .or(if r_idx == 0 {
                                tbl.borders.top
                            } else {
                                tbl.borders.inside_h
                            })
                            .or(default_border)
                    };
                    let bot_b = cell
                        .borders
                        .bottom
                        .or(if r_idx + 1 == row_count {
                            tbl.borders.bottom
                        } else {
                            tbl.borders.inside_h
                        })
                        .or(default_border);
                    let left_b = cell
                        .borders
                        .left
                        .or(if cell.col_start == 0 {
                            tbl.borders.left
                        } else {
                            tbl.borders.inside_v
                        })
                        .or(default_border);
                    let right_b = cell
                        .borders
                        .right
                        .or(if cell.col_start + cell.col_span >= cols {
                            tbl.borders.right
                        } else {
                            tbl.borders.inside_v
                        })
                        .or(default_border);

                    if let Some(s) = top_b {
                        draw_doc_border(
                            tbl_painter,
                            cell_rect.left(),
                            cell_rect.top(),
                            cell_rect.right(),
                            cell_rect.top(),
                            s,
                            z,
                        );
                    }
                    if let Some(s) = bot_b {
                        draw_doc_border(
                            tbl_painter,
                            cell_rect.left(),
                            cell_rect.bottom(),
                            cell_rect.right(),
                            cell_rect.bottom(),
                            s,
                            z,
                        );
                    }
                    if let Some(s) = left_b {
                        draw_doc_border(
                            tbl_painter,
                            cell_rect.left(),
                            cell_rect.top(),
                            cell_rect.left(),
                            cell_rect.bottom(),
                            s,
                            z,
                        );
                    }
                    if let Some(s) = right_b {
                        draw_doc_border(
                            tbl_painter,
                            cell_rect.right(),
                            cell_rect.top(),
                            cell_rect.right(),
                            cell_rect.bottom(),
                            s,
                            z,
                        );
                    }

                    // Draw cell contents honoring vertical alignment, clipped inside the cell.
                    let inner_rect = cell_rect.shrink2(vec2(mx, my));
                    let cell_painter = tbl_painter.with_clip_rect(cell_rect);
                    let mut item_y = match cell.valign {
                        CellVAlign::Top => inner_rect.top(),
                        CellVAlign::Center => {
                            inner_rect.top()
                                + ((inner_rect.height() - cell.content_h) * 0.5).max(0.0)
                        }
                        CellVAlign::Bottom => {
                            inner_rect.top() + (inner_rect.height() - cell.content_h).max(0.0)
                        }
                    };

                    for item in cell.items {
                        match item {
                            MeasuredCellItem::Galley {
                                galley,
                                align,
                                gap_after,
                            } => {
                                let gh = galley.size().y;
                                let gw = galley.size().x;
                                let gx = match align {
                                    Align::Center => (inner_rect.left()
                                        + (inner_rect.width() - gw) * 0.5)
                                        .max(inner_rect.left()),
                                    Align::Right => {
                                        (inner_rect.right() - gw).max(inner_rect.left())
                                    }
                                    Align::Left | Align::Justify => inner_rect.left(),
                                };
                                cell_painter.galley(pos2(gx, item_y), galley, Color32::TRANSPARENT);
                                item_y += gh + gap_after;
                            }
                            MeasuredCellItem::Image {
                                tex,
                                size: [iw, ih],
                                gap_after,
                            } => {
                                let img_rect = Rect::from_min_size(
                                    pos2(inner_rect.left(), item_y),
                                    vec2(iw, ih),
                                );
                                cell_painter.image(
                                    tex.id(),
                                    img_rect,
                                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                                item_y += ih + gap_after;
                            }
                            MeasuredCellItem::Placeholder(name, h) => {
                                cell_painter.text(
                                    pos2(inner_rect.left(), item_y),
                                    egui::Align2::LEFT_TOP,
                                    format!("Image: {name}"),
                                    TypeScale::mono_meta(),
                                    PAPER_MUTED,
                                );
                                item_y += h;
                            }
                        }
                    }
                }
                cur_y += row_h;
            }
        });
}

fn resolve_table_col_widths(tbl: &Table, cols: usize, max_w: f32, z: f32) -> Vec<f32> {
    let mut raw: Vec<f32> = if tbl.col_widths_pt.len() == cols {
        tbl.col_widths_pt
            .iter()
            .map(|&pt| (pt * 1.15 * z).max(36.0))
            .collect()
    } else {
        let mut widths = vec![0.0_f32; cols];
        for row in &tbl.rows {
            let mut c_idx = 0usize;
            for cell in &row.cells {
                let span = cell.col_span.max(1);
                if span == 1 {
                    if let (Some(w_pt), Some(slot)) = (cell.width_pt, widths.get_mut(c_idx)) {
                        let px = (w_pt * 1.15 * z).max(36.0);
                        if px > *slot {
                            *slot = px;
                        }
                    }
                }
                c_idx += span;
            }
        }
        let fallback = (max_w / cols as f32).max(52.0);
        for slot in &mut widths {
            if *slot <= 0.0 {
                *slot = fallback;
            }
        }
        widths
    };

    let sum: f32 = raw.iter().sum();
    if sum > max_w && (max_w / cols as f32) >= 44.0 {
        let ratio = max_w / sum;
        for w in &mut raw {
            *w = (*w * ratio).max(40.0);
        }
    } else if sum > 0.0 && sum < max_w * 0.72 && tbl.col_widths_pt.is_empty() {
        let ratio = max_w / sum;
        for w in &mut raw {
            *w *= ratio;
        }
    }
    raw
}

fn draw_doc_border(
    painter: &egui::Painter,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    side: BorderSide,
    z: f32,
) {
    if side.kind == BorderKind::None {
        return;
    }
    let color = side
        .color
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or(TABLE_BORDER);
    let base_w = match side.kind {
        BorderKind::Thick => side.width_pt.max(2.0),
        BorderKind::Double => 0.85,
        _ => side.width_pt.max(0.75),
    };
    let w = (base_w * z).clamp(0.75, 4.5);

    if side.kind == BorderKind::Dashed {
        draw_dashed_segment(
            painter,
            pos2(x0, y0),
            pos2(x1, y1),
            Stroke::new(w, color),
            4.0,
            3.0,
        );
        return;
    }

    painter.line_segment([pos2(x0, y0), pos2(x1, y1)], Stroke::new(w, color));
    if side.kind == BorderKind::Double {
        let (dx, dy) = if (x1 - x0).abs() >= (y1 - y0).abs() {
            (0.0_f32, 2.2_f32)
        } else {
            (2.2_f32, 0.0_f32)
        };
        let p0 = Pos2::new(x0 + dx, y0 + dy);
        let p1 = Pos2::new(x1 + dx, y1 + dy);
        painter.line_segment([p0, p1], Stroke::new(w, color));
    }
}

fn draw_dashed_segment(
    painter: &egui::Painter,
    p0: Pos2,
    p1: Pos2,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    let delta = p1 - p0;
    let total = delta.length();
    if total <= 0.5 {
        return;
    }
    let dir = delta / total;
    let step = (dash + gap).max(1.0);
    let mut dist = 0.0_f32;
    while dist < total {
        let end = (dist + dash).min(total);
        painter.line_segment([p0 + dir * dist, p0 + dir * end], stroke);
        dist += step;
    }
}

fn decode_image(ctx: &egui::Context, key: u64, bytes: &[u8]) -> Option<(TextureHandle, [f32; 2])> {
    let raw = bytes.to_vec();
    let decoded = guard::catch(move || {
        let img = image::load_from_memory(&raw).ok()?;
        let max_side = 4096u32;
        let img = if img.width() > max_side || img.height() > max_side {
            img.thumbnail(max_side, max_side)
        } else {
            img
        };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        Some((w as usize, h as usize, rgba.into_raw()))
    })
    .ok()
    .flatten()?;

    let (w, h, pixels) = decoded;
    let color = ColorImage::from_rgba_unmultiplied([w, h], &pixels);
    let tex = ctx.load_texture(format!("rich_img_{key}"), color, TextureOptions::LINEAR);
    Some((tex, [w as f32, h as f32]))
}
