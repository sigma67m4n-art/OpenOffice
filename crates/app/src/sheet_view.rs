//! Virtualized spreadsheet grid viewer (XLSX, XLS, ODS, CSV) with sticky
//! column headers, right-aligned numbers, sheet tabs, cell detail bar, and
//! smooth 1:1 pinch-to-zoom + button zoom.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Margin, Rect, RichText, Sense, Stroke,
};
use engine::BannerKind;
use fmt_sheet::{col_label, Workbook};
use ui_kit::{widgets, Palette, Radius, Spacing, Spring, TypeScale};

const BASE_ROW_HEIGHT: f32 = 36.0;
const BASE_HEADER_HEIGHT: f32 = 32.0;
const BASE_GUTTER_WIDTH: f32 = 48.0;

#[derive(Debug)]
pub struct SheetViewState {
    pub active_sheet: usize,
    pub selected_cell: Option<(usize, usize)>,
    pub zoom: Spring,
    pub scroll_offset: egui::Vec2,
    pub scroll_vel: egui::Vec2,
    was_dragging: bool,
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

    // Pinch-to-zoom and trackpad zoom across the whole spreadsheet grid.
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
                // Sheet tabs on the left (scrollable when multiple sheets exist).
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

                // Zoom controls on the right (- 100% +).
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
    let total_width: f32 = gutter_w + sheet.col_widths.iter().map(|w| w * z).sum::<f32>();
    let total_height: f32 = hdr_h + sheet.rows.len() as f32 * row_h;

    let viewport = ui.available_rect_before_wrap();
    let max_x = (total_width - viewport.width()).max(0.0);
    let max_y = (total_height - viewport.height()).max(0.0);

    // Kinetic momentum scrolling (1:1 drag + smooth exponential deceleration,
    // interruptible on touch-down) while ignoring two-finger pinch gestures.
    let (is_pinching, pointer_down, pointer_pos, pointer_delta, dt) = ui.ctx().input(|i| {
        (
            i.multi_touch().is_some(),
            i.pointer.primary_down(),
            i.pointer.interact_pos(),
            i.pointer.delta(),
            i.unstable_dt.clamp(1.0 / 120.0, 0.05),
        )
    });
    let in_grid = pointer_pos.is_some_and(|p| viewport.contains(p));

    if !is_pinching && pointer_down && in_grid {
        if !state.was_dragging {
            // Interrupt any active momentum immediately on finger down.
            state.scroll_vel = egui::Vec2::ZERO;
            state.was_dragging = true;
        }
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

    let scroll_out = egui::ScrollArea::both()
        .id_salt(("sheet_grid", state.active_sheet))
        .drag_to_scroll(false)
        .scroll_offset(state.scroll_offset)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Column header row (A, B, C, ...).
            let (hdr_rect, _) = ui.allocate_exact_size(vec2(total_width, hdr_h), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(hdr_rect, 0.0, palette.raised);
            let corner = Rect::from_min_size(hdr_rect.min, vec2(gutter_w, hdr_h));
            painter.rect_stroke(
                corner,
                0.0,
                Stroke::new(1.0_f32, palette.hairline),
                egui::StrokeKind::Inside,
            );

            let mut x = hdr_rect.left() + gutter_w;
            for (c_idx, &base_w) in sheet.col_widths.iter().enumerate() {
                let w = base_w * z;
                let cell_rect = Rect::from_min_size(pos2(x, hdr_rect.top()), vec2(w, hdr_h));
                painter.rect_stroke(
                    cell_rect,
                    0.0,
                    Stroke::new(1.0_f32, palette.hairline),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    cell_rect.center(),
                    Align2::CENTER_CENTER,
                    col_label(c_idx),
                    FontId::monospace(meta_font_px),
                    palette.text_secondary,
                );
                x += w;
            }

            // Virtualized data rows: only visible rows are painted.
            let clip = ui.clip_rect();
            let row_count = sheet.rows.len();
            let (body_rect, body_resp) =
                ui.allocate_exact_size(vec2(total_width, row_count as f32 * row_h), Sense::click());

            let first_row =
                (((clip.top() - body_rect.top()) / row_h).floor().max(0.0) as usize).min(row_count);
            let last_row = (((clip.bottom() - body_rect.top()) / row_h).ceil().max(0.0) as usize)
                .min(row_count);

            if body_resp.clicked() {
                if let Some(pos) = body_resp.interact_pointer_pos() {
                    let rel_y = pos.y - body_rect.top();
                    let rel_x = pos.x - body_rect.left() - gutter_w;
                    if rel_y >= 0.0 && rel_x >= 0.0 {
                        let r_idx = (rel_y / row_h) as usize;
                        if r_idx < row_count {
                            let mut acc = 0.0;
                            for (c_idx, &base_w) in sheet.col_widths.iter().enumerate() {
                                let w = base_w * z;
                                if rel_x < acc + w {
                                    state.selected_cell = Some((r_idx, c_idx));
                                    break;
                                }
                                acc += w;
                            }
                        }
                    }
                }
            }

            let painter = ui.painter();
            for r_idx in first_row..last_row {
                let y = body_rect.top() + r_idx as f32 * row_h;
                let row_bg = if r_idx % 2 == 0 {
                    palette.surface
                } else {
                    palette.desk
                };

                let gutter = Rect::from_min_size(pos2(body_rect.left(), y), vec2(gutter_w, row_h));
                painter.rect_filled(gutter, 0.0, palette.raised);
                painter.rect_stroke(
                    gutter,
                    0.0,
                    Stroke::new(1.0_f32, palette.hairline),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    gutter.center(),
                    Align2::CENTER_CENTER,
                    (r_idx + 1).to_string(),
                    FontId::monospace(meta_font_px),
                    palette.text_muted,
                );

                let row_cells = sheet.rows.get(r_idx);
                let mut cx = body_rect.left() + gutter_w;
                for (c_idx, &base_w) in sheet.col_widths.iter().enumerate() {
                    let w = base_w * z;
                    let cell_rect = Rect::from_min_size(pos2(cx, y), vec2(w, row_h));
                    if cell_rect.right() >= clip.left() && cell_rect.left() <= clip.right() {
                        let selected = state.selected_cell == Some((r_idx, c_idx));
                        let fill = if selected {
                            palette.accent.gamma_multiply(0.14)
                        } else {
                            row_bg
                        };
                        painter.rect_filled(cell_rect, 0.0, fill);
                        let stroke = if selected {
                            Stroke::new(1.5_f32, palette.accent)
                        } else {
                            Stroke::new(1.0_f32, palette.hairline)
                        };
                        painter.rect_stroke(cell_rect, 0.0, stroke, egui::StrokeKind::Inside);

                        if let Some(cell) = row_cells.and_then(|r| r.get(c_idx)) {
                            if !cell.text.is_empty() {
                                let pad = (6.0 * z).clamp(4.0, 12.0);
                                let cell_painter =
                                    painter.with_clip_rect(cell_rect.shrink2(vec2(pad, 2.0)));
                                let (anchor_pos, align, font) = if cell.align_right {
                                    (
                                        pos2(cell_rect.right() - pad, cell_rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        FontId::monospace(cell_font_px),
                                    )
                                } else {
                                    (
                                        pos2(cell_rect.left() + pad, cell_rect.center().y),
                                        Align2::LEFT_CENTER,
                                        FontId::proportional(cell_font_px),
                                    )
                                };
                                cell_painter.text(
                                    anchor_pos,
                                    align,
                                    &cell.text,
                                    font,
                                    palette.text_primary,
                                );
                            }
                        }
                    }
                    cx += w;
                }
            }
        });
    state.scroll_offset = vec2(
        scroll_out.state.offset.x.clamp(0.0, max_x),
        scroll_out.state.offset.y.clamp(0.0, max_y),
    );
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
