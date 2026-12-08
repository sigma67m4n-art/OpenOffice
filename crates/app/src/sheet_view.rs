//! Microsoft Excel-grade virtualized spreadsheet viewer (XLSX, XLS, ODS, CSV):
//! - Variable row heights & wrapped-text auto-expansion
//! - True ECMA-376 / BIFF8 freeze panes (`frozen_rows`, `frozen_cols`)
//! - Pinned column headers (A, B, C...) & row numbers (1, 2, 3...)
//! - Real Excel cell fills, 4-edge borders, fonts (bold/italic/size/color),
//!   horizontal & vertical alignment, multi-line wrapping, and merged spans
//! - 60 fps kinetic momentum scrolling + 1:1 pinch-to-zoom

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Rect, RichText,
    Sense, Stroke, TextFormat,
};
use engine::BannerKind;
use fmt_sheet::{
    col_label, BorderEdge, BorderStyle, CellAlign, CellStyle, CellVAlign, MergedRange, Sheet,
    Workbook,
};
use ui_kit::{semibold_family, widgets, Palette, Radius, Spacing, Spring, TypeScale};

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
                let coord = format!(
                    "{}{}",
                    col_label(sheet.col_offset + c),
                    sheet.row_offset + r + 1
                );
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
    let hdr_h = BASE_HEADER_HEIGHT * z;
    let gutter_w = BASE_GUTTER_WIDTH * z;
    let meta_font_px = (TypeScale::CAPTION * z).clamp(8.5, 22.0);

    // Precompute cumulative column x-offsets & wrapped/variable row y-offsets.
    let col_x = build_col_x(sheet, z);
    let row_y = build_row_y(sheet, &col_x, z);
    let content_w = col_x.last().copied().unwrap_or(0.0);
    let content_h = row_y.last().copied().unwrap_or(0.0);

    let avail = ui.available_size();
    let (viewport, resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());
    let data_rect = Rect::from_min_max(
        pos2(viewport.left() + gutter_w, viewport.top() + hdr_h),
        viewport.max,
    );

    let mut fc = sheet.frozen_cols.min(sheet.col_widths.len());
    let mut fr = sheet.frozen_rows.min(sheet.rows.len());
    let mut frozen_w = col_x.get(fc).copied().unwrap_or(0.0);
    let mut frozen_h = row_y.get(fr).copied().unwrap_or(0.0);
    if frozen_w > data_rect.width() * 0.55 {
        fc = 0;
        frozen_w = 0.0;
    }
    if frozen_h > data_rect.height() * 0.45 {
        fr = 0;
        frozen_h = 0.0;
    }

    let max_x = (content_w - data_rect.width()).max(0.0);
    let max_y = (content_h - data_rect.height()).max(0.0);

    handle_scroll_input(ui, viewport, max_x, max_y, state);

    // Tap to select cell (respecting freeze panes and merged regions).
    if resp.clicked() && state.drag_moved < 10.0 {
        if let Some(pos) = resp.interact_pointer_pos() {
            if data_rect.contains(pos) {
                let rel_x = pos.x - data_rect.left();
                let rel_y = pos.y - data_rect.top();
                let abs_x = if rel_x < frozen_w {
                    rel_x
                } else {
                    rel_x + state.scroll_offset.x
                };
                let abs_y = if rel_y < frozen_h {
                    rel_y
                } else {
                    rel_y + state.scroll_offset.y
                };
                if let (Some(r_idx), Some(c_idx)) =
                    (find_slot(&row_y, abs_y), find_slot(&col_x, abs_x))
                {
                    let (sel_r, sel_c) = find_merge(&sheet.merges, r_idx, c_idx)
                        .map_or((r_idx, c_idx), |mr| (mr.r0, mr.c0));
                    state.selected_cell = Some((sel_r, sel_c));
                }
            }
        }
    }

    let colors = GridColors::from_palette(palette);
    let painter = ui.painter();
    painter.rect_filled(viewport, 0.0, colors.sheet_bg);

    let grid_ctx = GridCtx {
        sheet,
        col_x: &col_x,
        row_y: &row_y,
        data_rect,
        z,
        selected_cell: state.selected_cell,
        palette,
        colors,
    };

    // 1. Scrollable body quadrant (fr..N, fc..M)
    let body_clip = Rect::from_min_max(
        pos2(data_rect.left() + frozen_w, data_rect.top() + frozen_h),
        data_rect.max,
    );
    paint_cell_quadrant(
        painter,
        &grid_ctx,
        body_clip,
        fr..sheet.rows.len(),
        fc..sheet.col_widths.len(),
        state.scroll_offset,
    );

    // 2. Left frozen columns (fr..N, 0..fc)
    if fc > 0 {
        let left_clip = Rect::from_min_max(
            pos2(data_rect.left(), data_rect.top() + frozen_h),
            pos2(data_rect.left() + frozen_w, data_rect.bottom()),
        );
        paint_cell_quadrant(
            painter,
            &grid_ctx,
            left_clip,
            fr..sheet.rows.len(),
            0..fc,
            vec2(0.0, state.scroll_offset.y),
        );
    }

    // 3. Top frozen rows (0..fr, fc..M)
    if fr > 0 {
        let top_clip = Rect::from_min_max(
            pos2(data_rect.left() + frozen_w, data_rect.top()),
            pos2(data_rect.right(), data_rect.top() + frozen_h),
        );
        paint_cell_quadrant(
            painter,
            &grid_ctx,
            top_clip,
            0..fr,
            fc..sheet.col_widths.len(),
            vec2(state.scroll_offset.x, 0.0),
        );
    }

    // 4. Top-left frozen corner (0..fr, 0..fc)
    if fr > 0 && fc > 0 {
        let corner_clip = Rect::from_min_max(
            data_rect.min,
            pos2(data_rect.left() + frozen_w, data_rect.top() + frozen_h),
        );
        paint_cell_quadrant(
            painter,
            &grid_ctx,
            corner_clip,
            0..fr,
            0..fc,
            egui::Vec2::ZERO,
        );
    }

    // Freeze pane divider lines.
    let freeze_stroke = Stroke::new(1.5_f32, colors.freeze_line);
    if fc > 0 {
        let x = data_rect.left() + frozen_w;
        painter.line_segment(
            [pos2(x, viewport.top()), pos2(x, data_rect.bottom())],
            freeze_stroke,
        );
    }
    if fr > 0 {
        let y = data_rect.top() + frozen_h;
        painter.line_segment(
            [pos2(viewport.left(), y), pos2(data_rect.right(), y)],
            freeze_stroke,
        );
    }

    // 5. Pinned column headers (A, B, C...) split into frozen + scrolled.
    paint_col_headers(
        painter,
        &grid_ctx,
        viewport,
        hdr_h,
        frozen_w,
        fc,
        state.scroll_offset.x,
        meta_font_px,
    );

    // 6. Pinned row gutter (1, 2, 3...) split into frozen + scrolled.
    paint_row_headers(
        painter,
        &grid_ctx,
        viewport,
        gutter_w,
        frozen_h,
        fr,
        state.scroll_offset.y,
        meta_font_px,
    );

    // 7. Top-left corner block above both headers.
    let corner = Rect::from_min_size(viewport.min, vec2(gutter_w, hdr_h));
    painter.rect_filled(corner, 0.0, colors.hdr_bg);
    painter.rect_stroke(
        corner,
        0.0,
        Stroke::new(1.0_f32, colors.hdr_border),
        egui::StrokeKind::Inside,
    );
}

#[derive(Clone, Copy)]
struct GridColors {
    sheet_bg: Color32,
    grid_line: Color32,
    hdr_bg: Color32,
    hdr_border: Color32,
    default_border: Color32,
    freeze_line: Color32,
}

impl GridColors {
    fn from_palette(palette: Palette) -> Self {
        if palette.dark {
            GridColors {
                sheet_bg: Color32::from_rgb(0x16, 0x16, 0x18),
                grid_line: Color32::from_rgb(0x2A, 0x2A, 0x2E),
                hdr_bg: Color32::from_rgb(0x1F, 0x1F, 0x23),
                hdr_border: Color32::from_rgb(0x32, 0x32, 0x38),
                default_border: Color32::from_rgb(0x8B, 0x90, 0x9A),
                freeze_line: Color32::from_rgb(0x52, 0x52, 0x5B),
            }
        } else {
            GridColors {
                sheet_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                grid_line: Color32::from_rgb(0xE2, 0xE8, 0xF0),
                hdr_bg: Color32::from_rgb(0xF3, 0xF4, 0xF6),
                hdr_border: Color32::from_rgb(0xD1, 0xD5, 0xDB),
                default_border: Color32::from_rgb(0x37, 0x41, 0x51),
                freeze_line: Color32::from_rgb(0x9C, 0xA3, 0xAF),
            }
        }
    }
}

struct GridCtx<'a> {
    sheet: &'a Sheet,
    col_x: &'a [f32],
    row_y: &'a [f32],
    data_rect: Rect,
    z: f32,
    selected_cell: Option<(usize, usize)>,
    palette: Palette,
    colors: GridColors,
}

fn build_col_x(sheet: &Sheet, z: f32) -> Vec<f32> {
    let mut col_x = Vec::with_capacity(sheet.col_widths.len() + 1);
    let mut acc = 0.0_f32;
    col_x.push(0.0);
    for &w in &sheet.col_widths {
        acc += w * z;
        col_x.push(acc);
    }
    col_x
}

fn build_row_y(sheet: &Sheet, col_x: &[f32], z: f32) -> Vec<f32> {
    let mut row_y = Vec::with_capacity(sheet.rows.len() + 1);
    let mut acc = 0.0_f32;
    row_y.push(0.0);

    for (r_idx, row) in sheet.rows.iter().enumerate() {
        let mut h = sheet.row_heights.get(r_idx).copied().unwrap_or(32.0) * z;
        for (c_idx, cell) in row.iter().enumerate() {
            if !cell.style.wrap_text && !cell.text.contains('\n') {
                continue;
            }
            if cell.text.is_empty() {
                continue;
            }
            let merge = find_merge(&sheet.merges, r_idx, c_idx);
            let span_c = match merge {
                Some(mr) if mr.r0 != r_idx || mr.c0 != c_idx => continue,
                Some(mr) if mr.r1 > mr.r0 => continue,
                Some(mr) => mr.c1,
                None => c_idx,
            };
            let x0 = col_x.get(c_idx).copied().unwrap_or(0.0);
            let x1 = col_x
                .get((span_c + 1).min(col_x.len().saturating_sub(1)))
                .copied()
                .unwrap_or(x0 + 64.0 * z);
            let inner_w = (x1 - x0 - 12.0 * z).max(24.0);
            let font_px = cell
                .style
                .font_size_pt
                .map(|pt| pt * 1.15 * z)
                .unwrap_or(TypeScale::SECONDARY * z)
                .clamp(8.5, 32.0);
            let chars_per_line = (inner_w / (font_px * 0.56)).max(4.0);
            let mut lines = 0usize;
            for raw_line in cell.text.split('\n') {
                let len = raw_line.chars().count().max(1);
                lines += (len as f32 / chars_per_line).ceil() as usize;
            }
            let needed = (lines.max(1) as f32) * (font_px * 1.32) + 12.0 * z;
            if needed > h {
                h = needed.min(360.0 * z);
            }
        }
        acc += h;
        row_y.push(acc);
    }
    row_y
}

fn handle_scroll_input(
    ui: &egui::Ui,
    viewport: Rect,
    max_x: f32,
    max_y: f32,
    state: &mut SheetViewState,
) {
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
}

fn paint_cell_quadrant(
    painter: &egui::Painter,
    g: &GridCtx<'_>,
    clip_rect: Rect,
    row_bounds: std::ops::Range<usize>,
    col_bounds: std::ops::Range<usize>,
    scroll: egui::Vec2,
) {
    if !clip_rect.is_positive() {
        return;
    }
    let quad_painter = painter.with_clip_rect(clip_rect);
    let rel_top = (clip_rect.top() - g.data_rect.top() + scroll.y).max(0.0);
    let rel_bot = (clip_rect.bottom() - g.data_rect.top() + scroll.y).max(0.0);

    let r_first = find_slot(g.row_y, rel_top)
        .unwrap_or(row_bounds.start)
        .max(row_bounds.start);
    let r_last =
        find_slot(g.row_y, rel_bot).map_or(row_bounds.end, |r| (r + 1).min(row_bounds.end));

    // Also include rows above `r_first` if a merged block starts earlier and reaches into view.
    let render_start = r_first.saturating_sub(12).max(row_bounds.start);

    for r_idx in render_start..r_last {
        let y0 = g.row_y.get(r_idx).copied().unwrap_or(0.0);
        let row_cells = g.sheet.rows.get(r_idx);

        for c_idx in col_bounds.clone() {
            let merge = find_merge(&g.sheet.merges, r_idx, c_idx);
            if let Some(mr) = merge {
                if mr.r0 != r_idx || mr.c0 != c_idx {
                    continue;
                }
            }

            let x0 = g.col_x.get(c_idx).copied().unwrap_or(0.0);
            let (end_r, end_c) = merge.map_or((r_idx, c_idx), |mr| {
                (
                    mr.r1.min(g.sheet.rows.len().saturating_sub(1)),
                    mr.c1.min(g.sheet.col_widths.len().saturating_sub(1)),
                )
            });
            let x1 = g.col_x.get(end_c + 1).copied().unwrap_or(x0);
            let y1 = g.row_y.get(end_r + 1).copied().unwrap_or(y0);

            let cell_rect = Rect::from_min_max(
                pos2(
                    g.data_rect.left() + x0 - scroll.x,
                    g.data_rect.top() + y0 - scroll.y,
                ),
                pos2(
                    g.data_rect.left() + x1 - scroll.x,
                    g.data_rect.top() + y1 - scroll.y,
                ),
            );

            if cell_rect.right() < clip_rect.left()
                || cell_rect.left() > clip_rect.right()
                || cell_rect.bottom() < clip_rect.top()
                || cell_rect.top() > clip_rect.bottom()
            {
                continue;
            }

            let cell = row_cells.and_then(|r| r.get(c_idx));
            let selected = g.selected_cell == Some((r_idx, c_idx));

            let bg = cell
                .and_then(|c| c.style.fill)
                .map(|[r, gr, b]| Color32::from_rgb(r, gr, b))
                .unwrap_or(g.colors.sheet_bg);
            quad_painter.rect_filled(cell_rect, 0.0, bg);
            if selected {
                quad_painter.rect_filled(cell_rect, 0.0, g.palette.accent.gamma_multiply(0.14));
            }

            if g.sheet.show_gridlines && cell.is_none_or(|c| c.style.fill.is_none()) {
                quad_painter.rect_stroke(
                    cell_rect,
                    0.0,
                    Stroke::new(0.75_f32, g.colors.grid_line),
                    egui::StrokeKind::Inside,
                );
            }

            if let Some(style) = cell.map(|c| &c.style) {
                paint_cell_borders(
                    &quad_painter,
                    cell_rect,
                    style,
                    g.colors.default_border,
                    g.z,
                );
            }

            if selected {
                quad_painter.rect_stroke(
                    cell_rect,
                    0.0,
                    Stroke::new(2.0_f32, g.palette.accent),
                    egui::StrokeKind::Inside,
                );
            }

            if let Some(cell) = cell {
                if !cell.text.is_empty() {
                    paint_cell_text(&quad_painter, clip_rect, cell_rect, cell, g.palette, g.z);
                }
            }
        }
    }
}

fn paint_cell_borders(
    painter: &egui::Painter,
    rect: Rect,
    style: &CellStyle,
    default_color: Color32,
    z: f32,
) {
    let edges = [
        (
            style.borders.top,
            rect.left(),
            rect.top(),
            rect.right(),
            rect.top(),
        ),
        (
            style.borders.bottom,
            rect.left(),
            rect.bottom(),
            rect.right(),
            rect.bottom(),
        ),
        (
            style.borders.left,
            rect.left(),
            rect.top(),
            rect.left(),
            rect.bottom(),
        ),
        (
            style.borders.right,
            rect.right(),
            rect.top(),
            rect.right(),
            rect.bottom(),
        ),
    ];

    for (edge, x0, y0, x1, y1) in edges {
        draw_excel_edge(painter, x0, y0, x1, y1, edge, default_color, z);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_excel_edge(
    painter: &egui::Painter,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    edge: BorderEdge,
    default_color: Color32,
    z: f32,
) {
    if edge.style == BorderStyle::None {
        return;
    }
    let color = edge
        .color
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or(default_color);
    let width = match edge.style {
        BorderStyle::Thin => 1.0_f32,
        BorderStyle::Medium => 1.8_f32,
        BorderStyle::Thick => 2.6_f32,
        BorderStyle::Double | BorderStyle::Dashed => 0.9_f32,
        BorderStyle::None => return,
    };
    let scaled_w = (width * z.clamp(0.75, 1.5)).clamp(0.8, 3.6);

    if edge.style == BorderStyle::Dashed {
        draw_dashed_segment(
            painter,
            pos2(x0, y0),
            pos2(x1, y1),
            Stroke::new(scaled_w, color),
            3.5,
            2.5,
        );
        return;
    }

    painter.line_segment([pos2(x0, y0), pos2(x1, y1)], Stroke::new(scaled_w, color));
    if edge.style == BorderStyle::Double {
        let (dx, dy) = if (x1 - x0).abs() >= (y1 - y0).abs() {
            (0.0_f32, -2.2_f32)
        } else {
            (-2.2_f32, 0.0_f32)
        };
        painter.line_segment(
            [pos2(x0 + dx, y0 + dy), pos2(x1 + dx, y1 + dy)],
            Stroke::new(scaled_w, color),
        );
    }
}

fn draw_dashed_segment(
    painter: &egui::Painter,
    p0: egui::Pos2,
    p1: egui::Pos2,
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

fn paint_cell_text(
    painter: &egui::Painter,
    quad_clip: Rect,
    cell_rect: Rect,
    cell: &fmt_sheet::Cell,
    palette: Palette,
    z: f32,
) {
    let fg = resolve_cell_fg(cell, palette);
    let pad = (6.0 * z).clamp(4.0, 12.0);
    let inner_clip = cell_rect.shrink2(vec2(pad, 2.0)).intersect(quad_clip);
    if !inner_clip.is_positive() {
        return;
    }
    let cell_painter = painter.with_clip_rect(inner_clip);

    let px = cell
        .style
        .font_size_pt
        .map(|pt| pt * 1.15 * z)
        .unwrap_or(TypeScale::SECONDARY * z)
        .clamp(8.5, 32.0);

    let family = if cell.style.bold {
        semibold_family()
    } else if cell.align_right && !cell.style.wrap_text {
        FontFamily::Monospace
    } else {
        FontFamily::Proportional
    };

    let h_align = match cell.style.align {
        CellAlign::Center => egui::Align::Center,
        CellAlign::Right => egui::Align::Max,
        CellAlign::Left => egui::Align::Min,
        CellAlign::Auto => {
            if cell.align_right {
                egui::Align::Max
            } else {
                egui::Align::Min
            }
        }
    };

    if cell.style.wrap_text || cell.text.contains('\n') {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = (cell_rect.width() - pad * 2.0).max(12.0);
        job.halign = h_align;
        let fmt = TextFormat {
            font_id: FontId::new(px, family),
            color: fg,
            italics: cell.style.italic,
            line_height: Some(px * 1.3),
            ..TextFormat::default()
        };
        job.append(&cell.text, 0.0, fmt);
        let galley = cell_painter.layout_job(job);
        let gy = match cell.style.valign {
            CellVAlign::Top => cell_rect.top() + 3.0 * z,
            CellVAlign::Center => {
                (cell_rect.center().y - galley.size().y * 0.5).max(cell_rect.top() + 2.0)
            }
            CellVAlign::Bottom => {
                (cell_rect.bottom() - galley.size().y - 3.0 * z).max(cell_rect.top() + 2.0)
            }
        };
        let gx = match h_align {
            egui::Align::Center => cell_rect.center().x - galley.size().x * 0.5,
            egui::Align::Max => cell_rect.right() - pad - galley.size().x,
            egui::Align::Min => cell_rect.left() + pad,
        };
        cell_painter.galley(pos2(gx, gy), galley, Color32::TRANSPARENT);
    } else {
        let font = FontId::new(px, family);
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &cell.text,
            0.0,
            TextFormat {
                font_id: font,
                color: fg,
                italics: cell.style.italic,
                ..TextFormat::default()
            },
        );
        let galley = cell_painter.layout_job(job);
        let gy = match cell.style.valign {
            CellVAlign::Top => cell_rect.top() + 3.0 * z,
            CellVAlign::Center | CellVAlign::Bottom => cell_rect.center().y - galley.size().y * 0.5,
        };
        let gx = match h_align {
            egui::Align::Center => cell_rect.center().x - galley.size().x * 0.5,
            egui::Align::Max => cell_rect.right() - pad - galley.size().x,
            egui::Align::Min => cell_rect.left() + pad,
        };
        cell_painter.galley(pos2(gx, gy), galley, Color32::TRANSPARENT);
    }
}

fn resolve_cell_fg(cell: &fmt_sheet::Cell, palette: Palette) -> Color32 {
    if let Some([r, g, b]) = cell.style.fg {
        if palette.dark && cell.style.fill.is_none() {
            let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
            if luma < 72.0 {
                return palette.text_primary;
            }
        }
        return Color32::from_rgb(r, g, b);
    }
    if let Some([r, g, b]) = cell.style.fill {
        let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
        if luma < 140.0 {
            Color32::WHITE
        } else {
            Color32::from_rgb(0x17, 0x17, 0x17)
        }
    } else {
        palette.text_primary
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_col_headers(
    painter: &egui::Painter,
    g: &GridCtx<'_>,
    viewport: Rect,
    hdr_h: f32,
    frozen_w: f32,
    fc: usize,
    scroll_x: f32,
    meta_font_px: f32,
) {
    let draw_band = |band_clip: Rect, range: std::ops::Range<usize>, sx: f32| {
        if !band_clip.is_positive() {
            return;
        }
        let p = painter.with_clip_rect(band_clip);
        p.rect_filled(band_clip, 0.0, g.colors.hdr_bg);
        for c_idx in range {
            let x0 = g.col_x.get(c_idx).copied().unwrap_or(0.0);
            let x1 = g.col_x.get(c_idx + 1).copied().unwrap_or(x0);
            let r = Rect::from_min_size(
                pos2(g.data_rect.left() + x0 - sx, viewport.top()),
                vec2(x1 - x0, hdr_h),
            );
            if r.right() < band_clip.left() || r.left() > band_clip.right() {
                continue;
            }
            let col_selected = g.selected_cell.is_some_and(|(_, sc)| sc == c_idx);
            if col_selected {
                p.rect_filled(r, 0.0, g.palette.accent.gamma_multiply(0.14));
            }
            p.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0_f32, g.colors.hdr_border),
                egui::StrokeKind::Inside,
            );
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                col_label(g.sheet.col_offset + c_idx),
                FontId::monospace(meta_font_px),
                if col_selected {
                    g.palette.accent
                } else {
                    g.palette.text_secondary
                },
            );
        }
    };

    let scrolled_clip = Rect::from_min_max(
        pos2(g.data_rect.left() + frozen_w, viewport.top()),
        pos2(viewport.right(), viewport.top() + hdr_h),
    );
    draw_band(scrolled_clip, fc..g.sheet.col_widths.len(), scroll_x);

    if fc > 0 {
        let frozen_clip = Rect::from_min_max(
            pos2(g.data_rect.left(), viewport.top()),
            pos2(g.data_rect.left() + frozen_w, viewport.top() + hdr_h),
        );
        draw_band(frozen_clip, 0..fc, 0.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_row_headers(
    painter: &egui::Painter,
    g: &GridCtx<'_>,
    viewport: Rect,
    gutter_w: f32,
    frozen_h: f32,
    fr: usize,
    scroll_y: f32,
    meta_font_px: f32,
) {
    let draw_band = |band_clip: Rect, bounds: std::ops::Range<usize>, sy: f32| {
        if !band_clip.is_positive() {
            return;
        }
        let p = painter.with_clip_rect(band_clip);
        p.rect_filled(band_clip, 0.0, g.colors.hdr_bg);
        let rel_top = (band_clip.top() - g.data_rect.top() + sy).max(0.0);
        let rel_bot = (band_clip.bottom() - g.data_rect.top() + sy).max(0.0);
        let r_first = find_slot(g.row_y, rel_top)
            .unwrap_or(bounds.start)
            .max(bounds.start);
        let r_last = find_slot(g.row_y, rel_bot).map_or(bounds.end, |r| (r + 1).min(bounds.end));

        for r_idx in r_first..r_last {
            let y0 = g.row_y.get(r_idx).copied().unwrap_or(0.0);
            let y1 = g.row_y.get(r_idx + 1).copied().unwrap_or(y0);
            let r = Rect::from_min_size(
                pos2(viewport.left(), g.data_rect.top() + y0 - sy),
                vec2(gutter_w, y1 - y0),
            );
            let row_selected = g.selected_cell.is_some_and(|(sr, _)| sr == r_idx);
            if row_selected {
                p.rect_filled(r, 0.0, g.palette.accent.gamma_multiply(0.14));
            }
            p.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0_f32, g.colors.hdr_border),
                egui::StrokeKind::Inside,
            );
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                (g.sheet.row_offset + r_idx + 1).to_string(),
                FontId::monospace(meta_font_px),
                if row_selected {
                    g.palette.accent
                } else {
                    g.palette.text_muted
                },
            );
        }
    };

    let scrolled_clip = Rect::from_min_max(
        pos2(viewport.left(), g.data_rect.top() + frozen_h),
        pos2(viewport.left() + gutter_w, viewport.bottom()),
    );
    draw_band(scrolled_clip, fr..g.sheet.rows.len(), scroll_y);

    if fr > 0 {
        let frozen_clip = Rect::from_min_max(
            pos2(viewport.left(), g.data_rect.top()),
            pos2(viewport.left() + gutter_w, g.data_rect.top() + frozen_h),
        );
        draw_band(frozen_clip, 0..fr, 0.0);
    }
}

fn find_slot(offsets: &[f32], pos: f32) -> Option<usize> {
    if pos < 0.0 || offsets.len() < 2 {
        return None;
    }
    let idx = offsets.partition_point(|&v| v <= pos);
    if idx == 0 {
        Some(0)
    } else if idx >= offsets.len() {
        None
    } else {
        Some(idx - 1)
    }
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
