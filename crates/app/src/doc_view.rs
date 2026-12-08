//! Rich document viewer for DOCX and ODT: real white paper sheets, styled
//! headings and multi-run paragraphs (`LayoutJob`), real bordered tables with
//! shading and column spans, aspect-fit embedded images, and 60 fps zoom.

use std::collections::HashMap;

use eframe::egui::{
    self, vec2, Color32, ColorImage, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke,
    TextFormat, TextureHandle, TextureOptions,
};
use engine::BannerKind;
use fmt_doc::{Align, DocBlock, Paragraph, RichDocument, Table};
use ui_kit::{medium_family, semibold_family, widgets, Palette, Radius, Spacing, TypeScale};

pub type DocImageCache = HashMap<usize, Option<(TextureHandle, [f32; 2])>>;

const PAPER_BG: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const PAPER_INK: Color32 = Color32::from_rgb(0x17, 0x17, 0x17);
const PAPER_MUTED: Color32 = Color32::from_rgb(0x6B, 0x72, 0x80);
const TABLE_BORDER: Color32 = Color32::from_rgb(0xD1, 0xD5, 0xDB);
const TABLE_HEADER_BG: Color32 = Color32::from_rgb(0xF3, 0xF4, 0xF6);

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
            let pad = (Spacing::XL * z.clamp(0.75, 1.25)).round();
            let content_w = (page_w - pad * 2.0).max(160.0);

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

                    // Split blocks into distinct paper pages on explicit PageBreak markers.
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
                            .inner_margin(Margin::same(pad as i8))
                            .show(ui, |ui| {
                                ui.set_width(content_w);
                                for (global_idx, block) in page_blocks {
                                    render_block(
                                        ctx,
                                        ui,
                                        global_idx,
                                        block,
                                        content_w,
                                        z,
                                        image_cache,
                                    );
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

fn render_block(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    idx: usize,
    block: &DocBlock,
    content_w: f32,
    z: f32,
    image_cache: &mut DocImageCache,
) {
    match block {
        DocBlock::Paragraph(p) => render_paragraph(ui, p, content_w, z, false),
        DocBlock::Table(tbl) => {
            ui.add_space(Spacing::SM * z);
            render_table(ui, tbl, content_w, z);
            ui.add_space(Spacing::MD * z);
        }
        DocBlock::Image { name, bytes } => {
            ui.add_space(Spacing::SM * z);
            let entry = image_cache
                .entry(idx)
                .or_insert_with(|| decode_image(ctx, idx, bytes));
            if let Some((tex, [iw, ih])) = entry {
                let target_w = (*iw * z).min(content_w).max(48.0);
                let aspect = (*ih / (*iw).max(1.0)).clamp(0.1, 4.0);
                let target_h = (target_w * aspect).min(560.0 * z);
                let final_w = (target_h / aspect).min(content_w);
                ui.vertical_centered(|ui| {
                    egui::Frame::NONE
                        .stroke(Stroke::new(1.0_f32, TABLE_BORDER))
                        .corner_radius(CornerRadius::same(Radius::TAG as u8))
                        .show(ui, |ui| {
                            ui.image((tex.id(), vec2(final_w, target_h)));
                        });
                });
            } else {
                ui.label(
                    RichText::new(format!("Image: {name}"))
                        .font(TypeScale::mono_meta())
                        .color(PAPER_MUTED),
                );
            }
            ui.add_space(Spacing::SM * z);
        }
        DocBlock::PageBreak => {}
    }
}

fn render_paragraph(ui: &mut egui::Ui, p: &Paragraph, max_w: f32, z: f32, in_table: bool) {
    let base_before = if p.heading > 0 && !in_table {
        p.space_before_pt.max(10.0)
    } else {
        p.space_before_pt
    };
    if base_before > 0.5 && !in_table {
        ui.add_space((base_before * z).min(28.0));
    }

    let indent = if p.list_marker.is_some() {
        (16.0 + f32::from(p.indent_level) * 14.0) * z
    } else {
        f32::from(p.indent_level) * 14.0 * z
    };

    let job = build_paragraph_job(p, z, in_table);
    let draw = |ui: &mut egui::Ui| {
        let align = match p.align {
            Align::Center => egui::Align::Center,
            Align::Right => egui::Align::Max,
            Align::Left | Align::Justify => egui::Align::Min,
        };
        ui.with_layout(egui::Layout::top_down(align), |ui| {
            ui.set_max_width((max_w - indent).max(60.0));
            ui.horizontal_top(|ui| {
                if indent > 0.0 {
                    ui.add_space(indent);
                }
                if let Some(marker) = &p.list_marker {
                    ui.label(
                        RichText::new(marker)
                            .font(FontId::new((14.0 * z).clamp(10.0, 26.0), medium_family()))
                            .color(PAPER_MUTED),
                    );
                    ui.add_space(4.0 * z);
                }
                ui.add(egui::Label::new(job).wrap());
            });
        });
    };

    if let Some([r, g, b]) = p.shading {
        egui::Frame::NONE
            .fill(Color32::from_rgb(r, g, b))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width((max_w - 16.0).max(60.0));
                draw(ui);
            });
    } else {
        draw(ui);
    }

    let after = if in_table {
        2.0
    } else if p.heading > 0 {
        p.space_after_pt.max(4.0)
    } else {
        p.space_after_pt.max(5.0)
    };
    ui.add_space((after * z).min(24.0));
}

fn build_paragraph_job(p: &Paragraph, z: f32, in_table: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let heading_pt = match p.heading {
        1 => Some(22.0),
        2 => Some(18.0),
        3 => Some(15.5),
        4..=6 => Some(14.0),
        _ => None,
    };
    let default_pt = if in_table { 12.5 } else { 14.0 };

    for run in &p.runs {
        if run.text.is_empty() {
            continue;
        }
        let pt = run
            .style
            .size_pt
            .map(|s| (s * 1.18).clamp(9.5, 34.0))
            .or(heading_pt)
            .unwrap_or(default_pt);
        let px = (pt * z).clamp(9.0, 44.0);
        let family = if p.heading > 0 || run.style.bold {
            semibold_family()
        } else {
            FontFamily::Proportional
        };
        let color = run
            .style
            .color
            .map(|[r, g, b]| Color32::from_rgb(r, g, b))
            .unwrap_or(PAPER_INK);

        let mut fmt = TextFormat {
            font_id: FontId::new(px, family),
            color,
            italics: run.style.italic,
            line_height: Some(px * if p.heading > 0 { 1.25 } else { 1.48 }),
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
        job.append(&run.text, 0.0, fmt);
    }
    job
}

fn render_table(ui: &mut egui::Ui, tbl: &Table, max_w: f32, z: f32) {
    let cols = tbl.col_count.max(1);
    let col_w = (max_w / cols as f32).max(48.0);
    let table_w = col_w * cols as f32;

    egui::ScrollArea::horizontal()
        .id_salt(("doc_tbl", tbl.rows.len(), cols))
        .show(ui, |ui| {
            egui::Frame::NONE
                .stroke(Stroke::new(1.0_f32, TABLE_BORDER))
                .corner_radius(CornerRadius::same(Radius::TAG as u8))
                .show(ui, |ui| {
                    ui.set_width(table_w);
                    for (r_idx, row) in tbl.rows.iter().enumerate() {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                            for cell in &row.cells {
                                let span = cell.col_span.max(1);
                                let cell_w = col_w * span as f32;
                                let bg = cell
                                    .shading
                                    .map(|[r, g, b]| Color32::from_rgb(r, g, b))
                                    .unwrap_or_else(|| {
                                        if row.is_header || r_idx == 0 {
                                            TABLE_HEADER_BG
                                        } else {
                                            PAPER_BG
                                        }
                                    });

                                egui::Frame::NONE
                                    .fill(bg)
                                    .stroke(Stroke::new(0.5_f32, TABLE_BORDER))
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.set_min_width((cell_w - 16.0).max(32.0));
                                        ui.set_max_width((cell_w - 16.0).max(32.0));
                                        if cell.paragraphs.is_empty() {
                                            ui.label(" ");
                                        } else {
                                            for p in &cell.paragraphs {
                                                render_paragraph(
                                                    ui,
                                                    p,
                                                    (cell_w - 16.0).max(32.0),
                                                    z,
                                                    true,
                                                );
                                            }
                                        }
                                    });
                            }
                        });
                    }
                });
        });
}

fn decode_image(
    ctx: &egui::Context,
    idx: usize,
    bytes: &[u8],
) -> Option<(TextureHandle, [f32; 2])> {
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
    let tex = ctx.load_texture(format!("rich_img_{idx}"), color, TextureOptions::LINEAR);
    Some((tex, [w as f32, h as f32]))
}
