//! Crisp vector icons drawn with egui::Painter (1.6 px stroke) plus the
//! signature folded-corner document glyph. No emoji, no icon font.

use std::f32::consts::PI;

use egui::{pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke};

/// Signature detail: a document silhouette with a folded top-right corner
/// tinted by the document family.
pub fn paint_folded_page(
    painter: &Painter,
    rect: Rect,
    accent: Color32,
    paper: Color32,
    outline: Color32,
) {
    let fold = rect.width() * 0.30;
    let body = vec![
        rect.left_top(),
        pos2(rect.right() - fold, rect.top()),
        pos2(rect.right(), rect.top() + fold),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    painter.add(Shape::convex_polygon(
        body,
        paper,
        Stroke::new(1.0_f32, outline),
    ));

    let corner = vec![
        pos2(rect.right() - fold, rect.top()),
        pos2(rect.right(), rect.top() + fold),
        pos2(rect.right() - fold, rect.top() + fold),
    ];
    painter.add(Shape::convex_polygon(corner, accent, Stroke::NONE));

    let bar_stroke = Stroke::new(1.25_f32, outline);
    let left = rect.left() + rect.width() * 0.22;
    let y1 = rect.top() + rect.height() * 0.56;
    let y2 = rect.top() + rect.height() * 0.72;
    painter.line_segment(
        [pos2(left, y1), pos2(rect.right() - rect.width() * 0.22, y1)],
        bar_stroke,
    );
    painter.line_segment(
        [pos2(left, y2), pos2(rect.right() - rect.width() * 0.38, y2)],
        bar_stroke,
    );
}

/// Calm minimalist emblem for the empty Home screen: two crisp overlapping sheets.
pub fn paint_empty_desk(
    painter: &Painter,
    center: Pos2,
    paper: Color32,
    hairline: Color32,
    accent: Color32,
) {
    let back = Rect::from_center_size(center + vec2(-12.0, -5.0), vec2(56.0, 72.0));
    painter.rect(
        back,
        CornerRadius::same(8),
        paper.gamma_multiply(0.92),
        Stroke::new(1.0_f32, hairline),
        egui::StrokeKind::Inside,
    );

    let front = Rect::from_center_size(center + vec2(10.0, 5.0), vec2(58.0, 74.0));
    paint_folded_page(painter, front, accent, paper, hairline);
}

/// iOS-style left chevron used in `< Recent` navigation buttons.
pub fn paint_chevron_left(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(2.0_f32, color);
    painter.line_segment(
        [
            pos2(center.x + 3.0, center.y - 6.5),
            pos2(center.x - 3.5, center.y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x - 3.5, center.y),
            pos2(center.x + 3.0, center.y + 6.5),
        ],
        stroke,
    );
}

/// iOS-style right disclosure chevron for grouped list rows.
pub fn paint_chevron_right(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.6_f32, color);
    painter.line_segment(
        [
            pos2(center.x - 2.5, center.y - 5.0),
            pos2(center.x + 2.5, center.y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x + 2.5, center.y),
            pos2(center.x - 2.5, center.y + 5.0),
        ],
        stroke,
    );
}

pub fn paint_info_icon(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    painter.circle_stroke(center, 8.0, stroke);
    painter.circle_filled(pos2(center.x, center.y - 3.5), 1.1, color);
    painter.line_segment(
        [
            pos2(center.x, center.y - 0.5),
            pos2(center.x, center.y + 4.2),
        ],
        stroke,
    );
}

pub fn paint_lock_icon(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.6_f32, color);
    let body = Rect::from_center_size(pos2(center.x, center.y + 3.5), vec2(15.0, 11.0));
    painter.rect_stroke(
        body,
        CornerRadius::same(3),
        stroke,
        egui::StrokeKind::Inside,
    );
    let shackle = Rect::from_center_size(pos2(center.x, center.y - 4.0), vec2(9.0, 7.5));
    painter.line_segment([shackle.left_bottom(), shackle.left_top()], stroke);
    painter.line_segment([shackle.left_top(), shackle.right_top()], stroke);
    painter.line_segment([shackle.right_top(), shackle.right_bottom()], stroke);
}

/// Sun (in dark mode) or crisp crescent moon (in light mode).
pub fn paint_theme_icon(painter: &Painter, center: Pos2, dark: bool, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    if dark {
        painter.circle_stroke(center, 3.6, stroke);
        for i in 0..8 {
            let angle = (i as f32) * (PI / 4.0);
            let (s, c) = angle.sin_cos();
            painter.line_segment(
                [
                    pos2(center.x + c * 5.8, center.y + s * 5.8),
                    pos2(center.x + c * 8.0, center.y + s * 8.0),
                ],
                stroke,
            );
        }
    } else {
        // True crescent polygon: outer arc + inner concave arc.
        let mut pts = Vec::with_capacity(28);
        let r_out = 7.0_f32;
        let start = -0.35 * PI;
        let end = 1.15 * PI;
        for i in 0..=14 {
            let t = i as f32 / 14.0;
            let a = start + (end - start) * t;
            pts.push(pos2(center.x + a.cos() * r_out, center.y + a.sin() * r_out));
        }
        let inner_center = pos2(center.x + 3.2, center.y - 2.6);
        let r_in = 5.8_f32;
        for i in 0..=12 {
            let t = i as f32 / 12.0;
            let a = 0.85 * PI - t * (1.05 * PI);
            pts.push(pos2(
                inner_center.x + a.cos() * r_in,
                inner_center.y + a.sin() * r_in,
            ));
        }
        painter.add(Shape::closed_line(pts, stroke));
    }
}
