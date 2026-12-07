//! Reusable controls with immediate pointer-down feedback and 44 dp touch targets.

use egui::{vec2, Align2, Color32, CornerRadius, FontId, Response, Sense, Stroke, Ui};

use crate::tokens::{Palette, Radius, Spacing, TypeScale};

/// Primary or secondary button that scales to 0.97 on pointer-down.
pub fn button(ui: &mut Ui, label: &str, primary: bool, palette: Palette) -> Response {
    let font = FontId::proportional(TypeScale::BODY);
    let text_galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        font,
        if primary {
            palette.on_accent
        } else {
            palette.text_primary
        },
    );
    let desired = vec2(
        (text_galley.size().x + Spacing::XL * 2.0).max(96.0),
        Spacing::TOUCH_ROW,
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
            palette.accent.gamma_multiply(0.88)
        } else {
            palette.accent
        };
        (base, Stroke::NONE)
    } else {
        let base = if pressed {
            palette.raised.gamma_multiply(0.92)
        } else {
            palette.raised
        };
        (base, Stroke::new(1.0_f32, palette.hairline))
    };

    ui.painter().rect(
        draw_rect,
        CornerRadius::same(Radius::CONTROL as u8),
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

/// Compact 44 dp tall toolbar button (min width 44 dp) for dense bars like PDF nav.
pub fn compact_button(ui: &mut Ui, label: &str, palette: Palette) -> Response {
    let font = FontId::proportional(TypeScale::SECONDARY);
    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, palette.text_primary);
    let desired = vec2(
        (text_galley.size().x + Spacing::MD * 2.0).max(Spacing::TOUCH_ROW),
        Spacing::TOUCH_ROW,
    );
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let pressed = response.is_pointer_button_down_on();
    let draw_rect = if pressed {
        rect.shrink(3.0)
    } else {
        rect.shrink2(vec2(0.0, 4.0))
    };

    let fill = if pressed {
        palette.raised.gamma_multiply(0.92)
    } else {
        palette.raised
    };
    ui.painter().rect(
        draw_rect,
        CornerRadius::same(Radius::CONTROL as u8),
        fill,
        Stroke::new(1.0_f32, palette.hairline),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        draw_rect.center() - text_galley.size() * 0.5,
        text_galley,
        Color32::TRANSPARENT,
    );
    response
}

/// 44x44 touch icon button with immediate press feedback.
pub fn icon_button(
    ui: &mut Ui,
    palette: Palette,
    paint_icon: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(Spacing::TOUCH_ROW, Spacing::TOUCH_ROW), Sense::click());
    let pressed = response.is_pointer_button_down_on();
    if pressed || response.hovered() {
        let bg = if pressed {
            palette.raised
        } else {
            palette.hairline
        };
        ui.painter().rect_filled(
            rect.shrink(4.0),
            CornerRadius::same(Radius::CONTROL as u8),
            bg,
        );
    }
    paint_icon(ui.painter(), rect.center(), palette.text_primary);
    response
}

/// Subtle warning strip shown when a file was opened in fallback mode.
pub fn notice_banner(ui: &mut Ui, text: &str, palette: Palette) {
    egui::Frame::NONE
        .fill(palette.warning_bg)
        .stroke(Stroke::new(1.0_f32, palette.hairline))
        .corner_radius(CornerRadius::same(Radius::CONTROL as u8))
        .inner_margin(egui::Margin::symmetric(
            Spacing::MD as i8,
            Spacing::SM as i8,
        ))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(text)
                    .size(TypeScale::SECONDARY)
                    .color(palette.warning_fg),
            );
        });
}

/// Quiet metadata key/value row used on the File Info screen.
pub fn meta_row(ui: &mut Ui, label: &str, value: &str, palette: Palette) {
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), Spacing::TOUCH_ROW),
        Sense::hover(),
    );
    ui.painter().text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(TypeScale::SECONDARY),
        palette.text_secondary,
    );
    ui.painter().text(
        egui::pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        value,
        FontId::monospace(TypeScale::SECONDARY),
        palette.text_primary,
    );
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0_f32, palette.hairline),
    );
}
