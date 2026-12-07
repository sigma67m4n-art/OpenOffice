//! Virtualized spreadsheet grid viewer (XLSX, XLS, ODS, CSV) with sticky
//! column headers, right-aligned numbers, sheet tabs, and a cell detail bar.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Margin, Rect, RichText, Sense, Stroke,
};
use engine::BannerKind;
use fmt_sheet::{col_label, Workbook};
use ui_kit::{widgets, Palette, Radius, Spacing, TypeScale};

const ROW_HEIGHT: f32 = 36.0;
const HEADER_HEIGHT: f32 = 32.0;
const GUTTER_WIDTH: f32 = 48.0;

#[derive(Debug, Default)]
pub struct SheetViewState {
    pub active_sheet: usize,
    pub selected_cell: Option<(usize, usize)>,
}

impl SheetViewState {
    pub fn reset(&mut self) {
        self.active_sheet = 0;
        self.selected_cell = None;
    }
}

pub fn show_bottom_bar(
    ctx: &egui::Context,
    workbook: &Workbook,
    state: &mut SheetViewState,
    bottom_inset: f32,
    palette: Palette,
) {
    if state.active_sheet >= workbook.sheets.len() {
        state.active_sheet = 0;
    }
    let Some(sheet) = workbook.sheets.get(state.active_sheet) else {
        return;
    };

    if workbook.sheets.len() <= 1 && state.selected_cell.is_none() {
        return;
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
                    ui.label(
                        RichText::new(cell_text)
                            .size(TypeScale::SECONDARY)
                            .color(palette.text_primary),
                    );
                });
                if workbook.sheets.len() > 1 {
                    ui.add_space(Spacing::SM);
                }
            }

            if workbook.sheets.len() > 1 {
                egui::ScrollArea::horizontal()
                    .id_salt("sheet_tabs_scroll")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (idx, s) in workbook.sheets.iter().enumerate() {
                                let active = idx == state.active_sheet;
                                let resp = sheet_tab(ui, &s.name, active, palette);
                                if resp.clicked() {
                                    state.active_sheet = idx;
                                    state.selected_cell = None;
                                }
                            }
                        });
                    });
            }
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

    let total_width: f32 = GUTTER_WIDTH + sheet.col_widths.iter().sum::<f32>();

    egui::ScrollArea::both()
        .id_salt(("sheet_grid", state.active_sheet))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Column header row (A, B, C, ...).
            let (hdr_rect, _) =
                ui.allocate_exact_size(vec2(total_width, HEADER_HEIGHT), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(hdr_rect, 0.0, palette.raised);
            let corner = Rect::from_min_size(hdr_rect.min, vec2(GUTTER_WIDTH, HEADER_HEIGHT));
            painter.rect_stroke(
                corner,
                0.0,
                Stroke::new(1.0_f32, palette.hairline),
                egui::StrokeKind::Inside,
            );

            let mut x = hdr_rect.left() + GUTTER_WIDTH;
            for (c_idx, &w) in sheet.col_widths.iter().enumerate() {
                let cell_rect =
                    Rect::from_min_size(pos2(x, hdr_rect.top()), vec2(w, HEADER_HEIGHT));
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
                    FontId::monospace(TypeScale::META),
                    palette.text_secondary,
                );
                x += w;
            }

            // Virtualized data rows: only visible rows are painted.
            let clip = ui.clip_rect();
            let row_count = sheet.rows.len();
            let (body_rect, body_resp) = ui.allocate_exact_size(
                vec2(total_width, row_count as f32 * ROW_HEIGHT),
                Sense::click(),
            );

            let first_row = (((clip.top() - body_rect.top()) / ROW_HEIGHT)
                .floor()
                .max(0.0) as usize)
                .min(row_count);
            let last_row = (((clip.bottom() - body_rect.top()) / ROW_HEIGHT)
                .ceil()
                .max(0.0) as usize)
                .min(row_count);

            if body_resp.clicked() {
                if let Some(pos) = body_resp.interact_pointer_pos() {
                    let rel_y = pos.y - body_rect.top();
                    let rel_x = pos.x - body_rect.left() - GUTTER_WIDTH;
                    if rel_y >= 0.0 && rel_x >= 0.0 {
                        let r_idx = (rel_y / ROW_HEIGHT) as usize;
                        if r_idx < row_count {
                            let mut acc = 0.0;
                            for (c_idx, &w) in sheet.col_widths.iter().enumerate() {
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
                let y = body_rect.top() + r_idx as f32 * ROW_HEIGHT;
                let row_bg = if r_idx % 2 == 0 {
                    palette.surface
                } else {
                    palette.desk
                };

                // Row number gutter.
                let gutter =
                    Rect::from_min_size(pos2(body_rect.left(), y), vec2(GUTTER_WIDTH, ROW_HEIGHT));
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
                    FontId::monospace(TypeScale::META),
                    palette.text_muted,
                );

                let row_cells = sheet.rows.get(r_idx);
                let mut cx = body_rect.left() + GUTTER_WIDTH;
                for (c_idx, &w) in sheet.col_widths.iter().enumerate() {
                    let cell_rect = Rect::from_min_size(pos2(cx, y), vec2(w, ROW_HEIGHT));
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
                                let cell_painter =
                                    painter.with_clip_rect(cell_rect.shrink2(vec2(6.0, 2.0)));
                                let (anchor_pos, align, font) = if cell.align_right {
                                    (
                                        pos2(cell_rect.right() - 8.0, cell_rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        FontId::monospace(TypeScale::SECONDARY),
                                    )
                                } else {
                                    (
                                        pos2(cell_rect.left() + 8.0, cell_rect.center().y),
                                        Align2::LEFT_CENTER,
                                        FontId::proportional(TypeScale::SECONDARY),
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
