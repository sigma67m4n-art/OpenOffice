//! Apple-inspired touch controls with immediate pointer-down feedback, 44+ dp
//! touch targets, and optical typography alignment.

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Response, Sense, Stroke, Ui};

use crate::icons;
use crate::tokens::{Palette, Radius, Spacing, TypeScale};

/// Primary button uses the high-contrast charcoal/off-white ramp per unslop;
/// secondary uses the card surface with a quiet hairline.
pub fn button(ui: &mut Ui, label: &str, primary: bool, palette: Palette) -> Response {
    let font = TypeScale::body_medium();
    let text_galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        font,
        if primary {
            palette.primary_btn_fg
        } else {
            palette.text_primary
        },
    );
    let height = if primary { 48.0 } else { Spacing::TOUCH_ROW };
    let min_w = if primary { 188.0 } else { 140.0 };
    let desired = vec2(
        (text_galley.size().x + Spacing::XXL * 1.5).max(min_w),
        height,
    );
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());

    let pressed = response.is_pointer_button_down_on();
    let draw_rect = if pressed {
        rect.shrink2(rect.size() * 0.015)
    } else {
        rect
    };

    let (fill, stroke) = if primary {
        let base = if pressed {
            palette.primary_btn_bg.gamma_multiply(0.84)
        } else {
            palette.primary_btn_bg
        };
        (base, Stroke::NONE)
    } else {
        let base = if pressed {
            palette.raised.gamma_multiply(0.88)
        } else {
            palette.surface
        };
        (base, Stroke::new(1.0_f32, palette.hairline))
    };

    ui.painter().rect(
        draw_rect,
        CornerRadius::same(Radius::BUTTON as u8),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        draw_rect.center() - text_galley.size() * 0.5,
        text_galley,
        Color32::TRANSPARENT,
    );
    response
}

/// Compact header button (`36 dp` visual inside `44 dp` touch height) for "Open".
pub fn header_primary_button(ui: &mut Ui, label: &str, palette: Palette) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        TypeScale::secondary(),
        palette.primary_btn_fg,
    );
    let desired = vec2(
        (galley.size().x + Spacing::LG * 2.0).max(72.0),
        Spacing::TOUCH_ROW,
    );
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let draw_rect = rect.shrink2(vec2(0.0, 4.0));
    let fill = if resp.is_pointer_button_down_on() {
        palette.primary_btn_bg.gamma_multiply(0.84)
    } else {
        palette.primary_btn_bg
    };
    ui.painter()
        .rect_filled(draw_rect, CornerRadius::same(Radius::CONTROL as u8), fill);
    ui.painter().galley(
        draw_rect.center() - galley.size() * 0.5,
        galley,
        Color32::TRANSPARENT,
    );
    resp
}

/// iOS-style `< Back` button tinted with the system accent color.
pub fn back_button(ui: &mut Ui, label: &str, palette: Palette) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), TypeScale::body(), palette.accent);
    let desired = vec2(22.0 + galley.size().x + 8.0, Spacing::TOUCH_ROW);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let color = if resp.is_pointer_button_down_on() {
        palette.accent.gamma_multiply(0.55)
    } else {
        palette.accent
    };
    icons::paint_chevron_left(
        ui.painter(),
        pos2(rect.left() + 8.0, rect.center().y),
        color,
    );
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), TypeScale::body(), color);
    ui.painter().galley(
        pos2(rect.left() + 18.0, rect.center().y - galley.size().y * 0.5),
        galley,
        Color32::TRANSPARENT,
    );
    resp
}

/// Compact `44 dp` touch button for floating pill bars (e.g., PDF `<`, `>`, `-`, `+`).
pub fn pill_action(ui: &mut Ui, label: &str, palette: Palette) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        TypeScale::body_medium(),
        palette.text_primary,
    );
    let desired = vec2((galley.size().x + 20.0).max(40.0), 40.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let pressed = response.is_pointer_button_down_on();
    if pressed || response.hovered() {
        let bg = if pressed {
            palette.raised
        } else {
            palette.raised.gamma_multiply(0.6)
        };
        ui.painter()
            .rect_filled(rect.shrink(2.0), CornerRadius::same(18), bg);
    }
    ui.painter().galley(
        rect.center() - galley.size() * 0.5,
        galley,
        Color32::TRANSPARENT,
    );
    response
}

/// Circular `44x44` touch icon button with subtle circular background on press.
pub fn icon_button(
    ui: &mut Ui,
    palette: Palette,
    tinted: bool,
    paint_icon: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(Spacing::TOUCH_ROW, Spacing::TOUCH_ROW), Sense::click());
    let pressed = response.is_pointer_button_down_on();
    let circle_r = 18.0;
    if pressed {
        ui.painter()
            .circle_filled(rect.center(), circle_r, palette.raised);
    } else if tinted {
        ui.painter()
            .circle_filled(rect.center(), circle_r, palette.surface);
        ui.painter().circle_stroke(
            rect.center(),
            circle_r,
            Stroke::new(1.0_f32, palette.hairline),
        );
    } else if response.hovered() {
        ui.painter()
            .circle_filled(rect.center(), circle_r, palette.raised.gamma_multiply(0.6));
    }
    paint_icon(ui.painter(), rect.center(), palette.text_primary);
    response
}

/// Quiet warning strip shown when a file was opened in fallback mode.
pub fn notice_banner(ui: &mut Ui, text: &str, palette: Palette) {
    egui::Frame::NONE
        .fill(palette.warning_bg)
        .stroke(Stroke::new(1.0_f32, palette.hairline))
        .corner_radius(CornerRadius::same(Radius::CONTROL as u8))
        .inner_margin(egui::Margin::symmetric(
            Spacing::LG as i8,
            Spacing::MD as i8,
        ))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(text)
                    .font(TypeScale::secondary())
                    .color(palette.warning_fg),
            );
        });
}

/// Inset metadata key/value row used on the File Info sheet and card screens.
pub fn meta_row(ui: &mut Ui, label: &str, value: &str, show_divider: bool, palette: Palette) {
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), Spacing::TOUCH_ROW),
        Sense::hover(),
    );
    ui.painter().text(
        pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        TypeScale::secondary(),
        palette.text_secondary,
    );
    ui.painter().text(
        pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        value,
        FontId::monospace(TypeScale::SECONDARY),
        palette.text_primary,
    );
    if show_divider {
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0_f32, palette.hairline),
        );
    }
}
