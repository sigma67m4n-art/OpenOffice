//! Vector icons drawn directly with egui::Painter (18 px, 1.5 stroke) plus the
//! signature folded-corner document glyph. No emoji, no icon font.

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
        Stroke::new(1.25_f32, outline),
    ));

    let corner = vec![
        pos2(rect.right() - fold, rect.top()),
        pos2(rect.right(), rect.top() + fold),
        pos2(rect.right() - fold, rect.top() + fold),
    ];
    painter.add(Shape::convex_polygon(corner, accent, Stroke::NONE));

    // Two quiet text bars inside the page so it reads immediately as a document.
    let bar_stroke = Stroke::new(1.25_f32, outline);
    let left = rect.left() + rect.width() * 0.22;
    let y1 = rect.top() + rect.height() * 0.56;
    let y2 = rect.top() + rect.height() * 0.72;
    painter.line_segment(
        [pos2(left, y1), pos2(rect.right() - rect.width() * 0.22, y1)],
        bar_stroke,
    );
    painter.line_segment(
        [pos2(left, y2), pos2(rect.right() - rect.width() * 0.36, y2)],
        bar_stroke,
    );
}

/// Calm desk illustration for the empty Home screen: two overlapping sheets.
pub fn paint_empty_desk(
    painter: &Painter,
    center: Pos2,
    paper: Color32,
    hairline: Color32,
    accent: Color32,
) {
    let back = Rect::from_center_size(center + vec2(-10.0, -4.0), vec2(52.0, 68.0));
    painter.rect(
        back,
        CornerRadius::same(6),
        paper,
        Stroke::new(1.0_f32, hairline),
        egui::StrokeKind::Inside,
    );

    let front = Rect::from_center_size(center + vec2(8.0, 4.0), vec2(54.0, 70.0));
    paint_folded_page(painter, front, accent, paper, hairline);
}

pub fn paint_back_arrow(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let r = 6.0;
    painter.line_segment(
        [pos2(center.x + r, center.y), pos2(center.x - r, center.y)],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x - 1.0, center.y - r + 1.0),
            pos2(center.x - r, center.y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x - 1.0, center.y + r - 1.0),
            pos2(center.x - r, center.y),
        ],
        stroke,
    );
}

pub fn paint_info_icon(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    painter.circle_stroke(center, 7.5, stroke);
    painter.circle_filled(pos2(center.x, center.y - 3.2), 1.0, color);
    painter.line_segment(
        [
            pos2(center.x, center.y - 0.5),
            pos2(center.x, center.y + 4.0),
        ],
        stroke,
    );
}

pub fn paint_lock_icon(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let body = Rect::from_center_size(pos2(center.x, center.y + 3.5), vec2(14.0, 10.0));
    painter.rect_stroke(
        body,
        CornerRadius::same(2),
        stroke,
        egui::StrokeKind::Inside,
    );
    let shackle = Rect::from_center_size(pos2(center.x, center.y - 4.0), vec2(8.0, 7.0));
    painter.line_segment([shackle.left_bottom(), shackle.left_top()], stroke);
    painter.line_segment([shackle.left_top(), shackle.right_top()], stroke);
    painter.line_segment([shackle.right_top(), shackle.right_bottom()], stroke);
}

pub fn paint_theme_icon(painter: &Painter, center: Pos2, dark: bool, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    if dark {
        // Sun: switch to light mode.
        painter.circle_stroke(center, 3.5, stroke);
        for &(dx, dy) in &[(0.0, -7.0), (0.0, 7.0), (-7.0, 0.0), (7.0, 0.0)] {
            painter.line_segment(
                [
                    pos2(center.x + dx * 0.78, center.y + dy * 0.78),
                    pos2(center.x + dx, center.y + dy),
                ],
                stroke,
            );
        }
    } else {
        // Crescent: switch to dark mode.
        painter.circle_stroke(center, 6.0, stroke);
        painter.circle_filled(
            pos2(center.x + 3.0, center.y - 2.0),
            4.5,
            Color32::TRANSPARENT,
        );
    }
}
