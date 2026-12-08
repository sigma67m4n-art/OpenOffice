//! Excel-grade virtualized spreadsheet viewer (XLSX, XLS, ODS, CSV) with:
//! - True pinned column headers (A, B, C...) and pinned row numbers (1, 2, 3...)
//! - Real XLSX cell fills, bold fonts, text colors, alignments, and merged cells
//! - 60 fps kinetic momentum scrolling (interruptible on touch-down) + 1:1 pinch zoom

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Rect, RichText,
    Sense, Stroke,
};
use engine::BannerKind;
use fmt_sheet::{col_label, CellAlign, MergedRange, Workbook};
use ui_kit::{semibold_family, widgets, Palette, Radius, Spacing, Spring, TypeScale};

const BASE_ROW_HEIGHT: f32 = 34.0;
const BASE_HEADER_HEIGHT: f32 = 30.0;
const BASE_GUTTER_WIDTH: f32 = 46.0;

#[derive(Debug)]
pub struct SheetViewState {
    pub active_sheet: usize,
    pub selected_cell: Option<(usize, usize)>,
    pub zoom: Spring,
    pub scroll_offset: egui::Vec2,
    pub scroll_vel: egui::Vec2,
    was_dragging: bool,
    drag_moved: f32,
}

impl Default for SheetViewState {
    fn default() -> Self {
        SheetViewState {
            active_sheet: 0,
            selected_cell: None,
            zoom: Spring::smooth(1.0),
            scroll_offset: egui::Vec2::ZERO,
            scroll_vel: egui::Vec2::ZERO,
            was_dragging: false,
            drag_moved: 0.0,
        }
    }
}

impl SheetViewState {
    pub fn reset(&mut self) {
        self.active_sheet = 0;
        self.selected_cell = None;
        self.zoom.snap(1.0);
        self.scroll_offset = egui::Vec2::ZERO;
        self.scroll_vel = egui::Vec2::ZERO;
        self.was_dragging = false;
        self.drag_moved = 0.0;
    }
}

pub fn show_bottom_bar(
    ctx: &egui::Context,
    workbook: &Workbook,
    state: &mut SheetViewState,
    reduced_motion: bool,
    bottom_inset: f32,
    palette: Palette,
) {
    if state.active_sheet >= workbook.sheets.len() {
        state.active_sheet = 0;
    }
    let Some(sheet) = workbook.sheets.get(state.active_sheet) else {
        return;
    };

    let (touch_zoom, wheel_zoom) = ctx.input(|i| {
        let mt = i.multi_touch().map(|m| m.zoom_delta);
        (mt, i.zoom_delta())
    });
    if let Some(zd) = touch_zoom {
        if (zd - 1.0).abs() > 0.0005 {
            state.zoom.snap((state.zoom.value * zd).clamp(0.5, 2.5));
            ctx.request_repaint();
        }
    } else if (wheel_zoom - 1.0).abs() > 0.001 {
        state
            .zoom
            .set_target((state.zoom.target * wheel_zoom).clamp(0.5, 2.5));
    }
    let dt = ctx.input(|i| i.unstable_dt).max(1.0 / 120.0);
    if state.zoom.step(dt, reduced_motion) {
        ctx.request_repaint();
    }

    egui::TopBottomPanel::bottom("sheet_bottom_bar")
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(palette.surface_floating)
                .stroke(Stroke::new(1.0_f32, palette.hairline))
                .inner_margin(Margin {
                    left: Spacing::LG as i8,
                    right: Spacing::LG as i8,
                    top: Spacing::SM as i8,
                    bottom: (bottom_inset + Spacing::SM) as i8,
                }),
        )
        .show(ctx, |ui| {
            if let Some((r, c)) = state.selected_cell {
                let cell_text = sheet
                    .rows
                    .get(r)
                    .and_then(|row| row.get(c))
                    .map_or("", |cell| cell.text.as_str());
                let coord = format!("{}{}", col_label(c), r + 1);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(coord)
                            .font(FontId::monospace(TypeScale::META))
                            .color(palette.accent),
                    );
                    ui.add_space(Spacing::SM);
                    ui.add(
                        egui::Label::new(
                            RichText::new(cell_text)
                                .size(TypeScale::SECONDARY)
                                .color(palette.text_primary),
                        )
                        .truncate(),
                    );
                });
                ui.add_space(Spacing::SM);
            }

            ui.horizontal(|ui| {
                let zoom_reserve = 148.0;
                let tabs_w = (ui.available_width() - zoom_reserve).max(60.0);
                ui.allocate_ui(vec2(tabs_w, 40.0), |ui| {
                    if workbook.sheets.len() > 1 {
                        egui::ScrollArea::horizontal()
                            .id_salt("sheet_tabs_scroll")
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for (idx, s) in workbook.sheets.iter().enumerate() {
                                        let active = idx == state.active_sheet;
                                        if sheet_tab(ui, &s.name, active, palette).clicked() {
                                            state.active_sheet = idx;
                                            state.selected_cell = None;
                                            state.scroll_offset = egui::Vec2::ZERO;
                                            state.scroll_vel = egui::Vec2::ZERO;
                                        }
                                    }
                                });
                            });
                    } else {
                        ui.horizontal_centered(|ui| {
                            ui.label(
                                RichText::new(&sheet.name)
                                    .font(TypeScale::mono_meta())
                                    .color(palette.text_muted),
                            );
                        });
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::pill_action(ui, "+", palette).clicked() {
                        state
                            .zoom
                            .set_target((state.zoom.target + 0.2).clamp(0.5, 2.5));
                    }
                    ui.label(
                        RichText::new(format!("{}%", (state.zoom.value * 100.0).round() as i32))
                            .font(FontId::monospace(TypeScale::CAPTION))
                            .color(palette.text_secondary),
                    );
                    if widgets::pill_action(ui, "-", palette).clicked() {
                        state
                            .zoom
                            .set_target((state.zoom.target - 0.2).clamp(0.5, 2.5));
                    }
                });
            });
        });
}

pub fn show_grid(
    ui: &mut egui::Ui,
    workbook: &Workbook,
    banner: Option<BannerKind>,
    state: &mut SheetViewState,
    palette: Palette,
) {
    if state.active_sheet >= workbook.sheets.len() {
        state.active_sheet = 0;
    }

    if let Some(kind) = banner {
        let msg = match kind {
            BannerKind::Partial => strings::BANNER_PARTIAL,
            BannerKind::Truncated => strings::BANNER_TRUNCATED,
            BannerKind::Rough => strings::BANNER_ROUGH,
            BannerKind::PlainTextPreview => strings::BANNER_PLAIN_PREVIEW,
        };
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(Spacing::MD as i8, Spacing::SM as i8))
            .show(ui, |ui| {
                widgets::notice_banner(ui, msg, palette);
            });
    }

    let Some(sheet) = workbook.sheets.get(state.active_sheet) else {
        return;
    };

    if sheet.rows.is_empty() || sheet.col_count == 0 {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new(strings::SHEET_EMPTY)
                    .size(TypeScale::SECONDARY)
                    .color(palette.text_secondary),
            );
        });
        return;
    }

    let z = state.zoom.value.clamp(0.5, 2.5);
    let row_h = BASE_ROW_HEIGHT * z;
    let hdr_h = BASE_HEADER_HEIGHT * z;
    let gutter_w = BASE_GUTTER_WIDTH * z;
    let cell_font_px = (TypeScale::SECONDARY * z).clamp(9.0, 28.0);
    let meta_font_px = (TypeScale::CAPTION * z).clamp(8.5, 22.0);

    // Precompute cumulative column x-offsets for O(1) lookup and merged spans.
    let mut col_x = Vec::with_capacity(sheet.col_widths.len() + 1);
    let mut acc = 0.0_f32;
    col_x.push(0.0);
    for &w in &sheet.col_widths {
        acc += w * z;
        col_x.push(acc);
    }
    let content_w = acc;
    let content_h = sheet.rows.len() as f32 * row_h;

    let avail = ui.available_size();
    let (viewport, resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());
    let data_rect = Rect::from_min_max(
        pos2(viewport.left() + gutter_w, viewport.top() + hdr_h),
        viewport.max,
    );

    let max_x = (content_w - data_rect.width()).max(0.0);
    let max_y = (content_h - data_rect.height()).max(0.0);

    // Kinetic momentum scrolling + trackpad/wheel scroll (pinned headers stay put!).
    let (is_pinching, pointer_down, pointer_pos, pointer_delta, smooth_scroll, dt) =
        ui.ctx().input(|i| {
            (
                i.multi_touch().is_some(),
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
                i.pointer.delta(),
                i.smooth_scroll_delta,
                i.unstable_dt.clamp(1.0 / 120.0, 0.05),
            )
        });

    if smooth_scroll != egui::Vec2::ZERO && pointer_pos.is_some_and(|p| viewport.contains(p)) {
        state.scroll_offset = vec2(
            (state.scroll_offset.x - smooth_scroll.x).clamp(0.0, max_x),
            (state.scroll_offset.y - smooth_scroll.y).clamp(0.0, max_y),
        );
    }

    let in_grid = pointer_pos.is_some_and(|p| viewport.contains(p));
    if !is_pinching && pointer_down && in_grid {
        if !state.was_dragging {
            state.scroll_vel = egui::Vec2::ZERO;
            state.drag_moved = 0.0;
            state.was_dragging = true;
        }
        state.drag_moved += pointer_delta.length();
        state.scroll_offset = vec2(
            (state.scroll_offset.x - pointer_delta.x).clamp(0.0, max_x),
            (state.scroll_offset.y - pointer_delta.y).clamp(0.0, max_y),
        );
        let inst_vel = pointer_delta / dt;
        state.scroll_vel = state.scroll_vel * 0.55 + inst_vel * 0.45;
    } else {
        state.was_dragging = false;
        if is_pinching {
            state.scroll_vel = egui::Vec2::ZERO;
        } else if state.scroll_vel.length() > 14.0 {
            state.scroll_offset = vec2(
                (state.scroll_offset.x - state.scroll_vel.x * dt).clamp(0.0, max_x),
                (state.scroll_offset.y - state.scroll_vel.y * dt).clamp(0.0, max_y),
            );
            let decay = 0.93_f32.powf(dt * 60.0);
            state.scroll_vel *= decay;
            if state.scroll_offset.x <= 0.0 || state.scroll_offset.x >= max_x {
                state.scroll_vel.x = 0.0;
            }
            if state.scroll_offset.y <= 0.0 || state.scroll_offset.y >= max_y {
                state.scroll_vel.y = 0.0;
            }
            ui.ctx().request_repaint();
        } else {
            state.scroll_vel = egui::Vec2::ZERO;
        }
    }

    // Tap to select cell (ignore taps that were actually drags).
    if resp.clicked() && state.drag_moved < 10.0 {
        if let Some(pos) = resp.interact_pointer_pos() {
            if data_rect.contains(pos) {
                let abs_x = pos.x - data_rect.left() + state.scroll_offset.x;
                let abs_y = pos.y - data_rect.top() + state.scroll_offset.y;
                let r_idx = (abs_y / row_h) as usize;
                if r_idx < sheet.rows.len() {
                    if let Some(c_idx) = find_col(&col_x, abs_x) {
                        state.selected_cell = Some((r_idx, c_idx));
                    }
                }
            }
        }
    }

    // Crisp Excel-like grid colors (real white cells in light mode, clean dark in dark mode).
    let sheet_bg = if palette.dark {
        Color32::from_rgb(0x16, 0x16, 0x18)
    } else {
        Color32::from_rgb(0xFF, 0xFF, 0xFF)
    };
    let grid_line = if palette.dark {
        Color32::from_rgb(0x2A, 0x2A, 0x2E)
    } else {
        Color32::from_rgb(0xE2, 0xE8, 0xF0)
    };
    let hdr_bg = if palette.dark {
        Color32::from_rgb(0x1F, 0x1F, 0x23)
    } else {
        Color32::from_rgb(0xF3, 0xF4, 0xF6)
    };
    let hdr_border = if palette.dark {
        Color32::from_rgb(0x32, 0x32, 0x38)
    } else {
        Color32::from_rgb(0xD1, 0xD5, 0xDB)
    };

    let painter = ui.painter();
    painter.rect_filled(viewport, 0.0, sheet_bg);

    let first_row =
        ((state.scroll_offset.y / row_h).floor().max(0.0) as usize).min(sheet.rows.len());
    let last_row = (((state.scroll_offset.y + data_rect.height()) / row_h)
        .ceil()
        .max(0.0) as usize)
        .min(sheet.rows.len());

    // 1. Paint scrollable data cells inside `data_rect` clip.
    let data_painter = painter.with_clip_rect(data_rect);
    for r_idx in first_row..last_row {
        let y = data_rect.top() + r_idx as f32 * row_h - state.scroll_offset.y;
        let row_cells = sheet.rows.get(r_idx);

        for c_idx in 0..sheet.col_widths.len() {
            // Skip cells covered by the interior of a merged range.
            if let Some(mr) = find_merge(&sheet.merges, r_idx, c_idx) {
                if mr.r0 != r_idx || mr.c0 != c_idx {
                    continue;
                }
            }

            let x0 = *col_x.get(c_idx).unwrap_or(&0.0);
            let (end_r, end_c) =
                find_merge(&sheet.merges, r_idx, c_idx).map_or((r_idx, c_idx), |mr| {
                    (
                        mr.r1.min(sheet.rows.len().saturating_sub(1)),
                        mr.c1.min(sheet.col_widths.len().saturating_sub(1)),
                    )
                });
            let x1 = *col_x.get(end_c + 1).unwrap_or(&x0);
            let cell_h = (end_r - r_idx + 1) as f32 * row_h;
            let cell_rect = Rect::from_min_size(
                pos2(data_rect.left() + x0 - state.scroll_offset.x, y),
                vec2(x1 - x0, cell_h),
            );

            if cell_rect.right() < data_rect.left() || cell_rect.left() > data_rect.right() {
                continue;
            }

            let cell = row_cells.and_then(|r| r.get(c_idx));
            let selected = state.selected_cell == Some((r_idx, c_idx));

            let bg = if let Some([r, g, b]) = cell.and_then(|c| c.style.fill) {
                Color32::from_rgb(r, g, b)
            } else {
                sheet_bg
            };
            data_painter.rect_filled(cell_rect, 0.0, bg);
            if selected {
                data_painter.rect_filled(cell_rect, 0.0, palette.accent.gamma_multiply(0.14));
            }

            let stroke = if selected {
                Stroke::new(2.0_f32, palette.accent)
            } else {
                Stroke::new(1.0_f32, grid_line)
            };
            data_painter.rect_stroke(cell_rect, 0.0, stroke, egui::StrokeKind::Inside);

            if let Some(cell) = cell {
                if !cell.text.is_empty() {
                    let fg = if let Some([r, g, b]) = cell.style.fg {
                        Color32::from_rgb(r, g, b)
                    } else if let Some([r, g, b]) = cell.style.fill {
                        // Ensure crisp legibility on colored Excel fills.
                        let luma =
                            0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
                        if luma < 140.0 {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(0x17, 0x17, 0x17)
                        }
                    } else {
                        palette.text_primary
                    };

                    let pad = (7.0 * z).clamp(4.0, 12.0);
                    let cell_clip = data_painter
                        .with_clip_rect(cell_rect.shrink2(vec2(pad, 2.0)).intersect(data_rect));
                    let family = if cell.style.bold {
                        semibold_family()
                    } else if cell.align_right {
                        FontFamily::Monospace
                    } else {
                        FontFamily::Proportional
                    };
                    let font = FontId::new(cell_font_px, family);

                    let (anchor, align) = match cell.style.align {
                        CellAlign::Center => (cell_rect.center(), Align2::CENTER_CENTER),
                        CellAlign::Right => (
                            pos2(cell_rect.right() - pad, cell_rect.center().y),
                            Align2::RIGHT_CENTER,
                        ),
                        CellAlign::Left => (
                            pos2(cell_rect.left() + pad, cell_rect.center().y),
                            Align2::LEFT_CENTER,
                        ),
                        CellAlign::Auto => {
                            if cell.align_right {
                                (
                                    pos2(cell_rect.right() - pad, cell_rect.center().y),
                                    Align2::RIGHT_CENTER,
                                )
                            } else {
                                (
                                    pos2(cell_rect.left() + pad, cell_rect.center().y),
                                    Align2::LEFT_CENTER,
                                )
                            }
                        }
                    };
                    cell_clip.text(anchor, align, &cell.text, font, fg);
                }
            }
        }
    }

    // 2. Paint PINNED top column headers (A, B, C...).
    let col_hdr_clip_rect = Rect::from_min_max(
        pos2(viewport.left() + gutter_w, viewport.top()),
        pos2(viewport.right(), viewport.top() + hdr_h),
    );
    let col_hdr_painter = painter.with_clip_rect(col_hdr_clip_rect);
    col_hdr_painter.rect_filled(col_hdr_clip_rect, 0.0, hdr_bg);
    for c_idx in 0..sheet.col_widths.len() {
        let x0 = *col_x.get(c_idx).unwrap_or(&0.0);
        let x1 = *col_x.get(c_idx + 1).unwrap_or(&x0);
        let r = Rect::from_min_size(
            pos2(
                data_rect.left() + x0 - state.scroll_offset.x,
                viewport.top(),
            ),
            vec2(x1 - x0, hdr_h),
        );
        if r.right() < col_hdr_clip_rect.left() || r.left() > col_hdr_clip_rect.right() {
            continue;
        }
        let col_selected = state.selected_cell.is_some_and(|(_, sc)| sc == c_idx);
        if col_selected {
            col_hdr_painter.rect_filled(r, 0.0, palette.accent.gamma_multiply(0.14));
        }
        col_hdr_painter.rect_stroke(
            r,
            0.0,
            Stroke::new(1.0_f32, hdr_border),
            egui::StrokeKind::Inside,
        );
        col_hdr_painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            col_label(c_idx),
            FontId::monospace(meta_font_px),
            if col_selected {
                palette.accent
            } else {
                palette.text_secondary
            },
        );
    }

    // 3. Paint PINNED left row gutter (1, 2, 3...).
    let row_hdr_clip_rect = Rect::from_min_max(
        pos2(viewport.left(), viewport.top() + hdr_h),
        pos2(viewport.left() + gutter_w, viewport.bottom()),
    );
    let row_hdr_painter = painter.with_clip_rect(row_hdr_clip_rect);
    row_hdr_painter.rect_filled(row_hdr_clip_rect, 0.0, hdr_bg);
    for r_idx in first_row..last_row {
        let y = data_rect.top() + r_idx as f32 * row_h - state.scroll_offset.y;
        let r = Rect::from_min_size(pos2(viewport.left(), y), vec2(gutter_w, row_h));
        let row_selected = state.selected_cell.is_some_and(|(sr, _)| sr == r_idx);
        if row_selected {
            row_hdr_painter.rect_filled(r, 0.0, palette.accent.gamma_multiply(0.14));
        }
        row_hdr_painter.rect_stroke(
            r,
            0.0,
            Stroke::new(1.0_f32, hdr_border),
            egui::StrokeKind::Inside,
        );
        row_hdr_painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            (r_idx + 1).to_string(),
            FontId::monospace(meta_font_px),
            if row_selected {
                palette.accent
            } else {
                palette.text_muted
            },
        );
    }

    // 4. Paint top-left corner cell above both pinned headers.
    let corner = Rect::from_min_size(viewport.min, vec2(gutter_w, hdr_h));
    painter.rect_filled(corner, 0.0, hdr_bg);
    painter.rect_stroke(
        corner,
        0.0,
        Stroke::new(1.0_f32, hdr_border),
        egui::StrokeKind::Inside,
    );
}

fn find_col(col_x: &[f32], x: f32) -> Option<usize> {
    if x < 0.0 || col_x.len() < 2 {
        return None;
    }
    for i in 0..col_x.len().saturating_sub(1) {
        let a = *col_x.get(i)?;
        let b = *col_x.get(i + 1)?;
        if x >= a && x < b {
            return Some(i);
        }
    }
    None
}

fn find_merge(merges: &[MergedRange], r: usize, c: usize) -> Option<MergedRange> {
    merges
        .iter()
        .copied()
        .find(|m| r >= m.r0 && r <= m.r1 && c >= m.c0 && c <= m.c1)
}

fn sheet_tab(ui: &mut egui::Ui, name: &str, active: bool, palette: Palette) -> egui::Response {
    let font = FontId::proportional(TypeScale::SECONDARY);
    let galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        font,
        if active {
            palette.text_primary
        } else {
            palette.text_secondary
        },
    );
    let size = vec2((galley.size().x + Spacing::LG * 2.0).max(72.0), 36.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());

    let fill = if active {
        palette.raised
    } else if resp.is_pointer_button_down_on() {
        palette.raised.gamma_multiply(0.7)
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        Stroke::new(1.0_f32, palette.hairline)
    } else {
        Stroke::NONE
    };

    ui.painter().rect(
        rect,
        CornerRadius::same(Radius::CONTROL as u8),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        rect.center() - galley.size() * 0.5,
        galley,
        Color32::TRANSPARENT,
    );
    resp
}
