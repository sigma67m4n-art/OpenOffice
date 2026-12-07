//! Crisp vector icons (18 px, 1.5 px stroke) drawn with exact geometry so
//! there are zero glitches, self-intersections, or emoji anywhere in the UI.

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

/// Empty-state Open Folio brand mark: two crisp rounded sheets meeting at a
/// center spine with a circular aperture, matching the app icon.
pub fn paint_empty_desk(
    painter: &Painter,
    center: Pos2,
    paper: Color32,
    desk: Color32,
    hairline: Color32,
    accent: Color32,
) {
    let left = Rect::from_min_max(
        pos2(center.x - 36.0, center.y - 38.0),
        pos2(center.x, center.y + 38.0),
    );
    let right = Rect::from_min_max(
        pos2(center.x, center.y - 38.0),
        pos2(center.x + 36.0, center.y + 38.0),
    );

    painter.rect(
        left,
        CornerRadius {
            nw: 10,
            sw: 10,
            ne: 4,
            se: 4,
        },
        paper,
        Stroke::new(1.0_f32, hairline),
        egui::StrokeKind::Inside,
    );
    painter.rect(
        right,
        CornerRadius {
            nw: 4,
            sw: 4,
            ne: 10,
            se: 10,
        },
        paper.gamma_multiply(0.95),
        Stroke::new(1.0_f32, hairline),
        egui::StrokeKind::Inside,
    );

    // Central negative-space "O" aperture echoed from the Open Folio app icon.
    painter.circle(center, 15.0, desk, Stroke::new(1.5_f32, accent));
}

/// Connected left chevron (`<`) for navigation back buttons.
pub fn paint_chevron_left(painter: &Painter, center: Pos2, color: Color32) {
    let pts = vec![
        pos2(center.x + 3.0, center.y - 6.0),
        pos2(center.x - 3.0, center.y),
        pos2(center.x + 3.0, center.y + 6.0),
    ];
    painter.add(Shape::line(pts, Stroke::new(1.6_f32, color)));
}

/// Connected right disclosure chevron (`>`) for grouped list rows.
pub fn paint_chevron_right(painter: &Painter, center: Pos2, color: Color32) {
    let pts = vec![
        pos2(center.x - 2.5, center.y - 5.0),
        pos2(center.x + 2.5, center.y),
        pos2(center.x - 2.5, center.y + 5.0),
    ];
    painter.add(Shape::line(pts, Stroke::new(1.5_f32, color)));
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

/// Lucide-style padlock with a smooth semicircular shackle.
pub fn paint_lock_icon(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let body = Rect::from_center_size(pos2(center.x, center.y + 3.5), vec2(15.0, 10.5));
    painter.rect_stroke(
        body,
        CornerRadius::same(3),
        stroke,
        egui::StrokeKind::Inside,
    );

    let arch_center = pos2(center.x, center.y - 4.0);
    let r = 4.2_f32;
    let mut shackle = Vec::with_capacity(15);
    shackle.push(pos2(center.x - r, body.top()));
    for i in 0..=12 {
        let a = PI + (i as f32 / 12.0) * PI;
        shackle.push(pos2(
            arch_center.x + a.cos() * r,
            arch_center.y + a.sin() * r,
        ));
    }
    shackle.push(pos2(center.x + r, body.top()));
    painter.add(Shape::line(shackle, stroke));
}

/// Sun (dark mode) or mathematically exact crescent moon (light mode) computed
/// from true circle-circle intersection points so it never glitches or crosses.
pub fn paint_theme_icon(
    painter: &Painter,
    center: Pos2,
    dark: bool,
    rotation_rad: f32,
    color: Color32,
) {
    let stroke = Stroke::new(1.5_f32, color);
    if dark {
        painter.circle_stroke(center, 3.4, stroke);
        for i in 0..8 {
            let angle = rotation_rad + (i as f32) * (PI / 4.0);
            let (s, c) = angle.sin_cos();
            painter.line_segment(
                [
                    pos2(center.x + c * 5.6, center.y + s * 5.6),
                    pos2(center.x + c * 7.8, center.y + s * 7.8),
                ],
                stroke,
            );
        }
    } else {
        // Outer circle C1 = (0, 0), R = 6.8; cutout circle C2 = (3.4, -3.4), r = 5.4.
        let r1 = 6.8_f32;
        let r2 = 5.4_f32;
        let dx = 3.4_f32;
        let dy = -3.4_f32;
        let d = (dx * dx + dy * dy).sqrt();
        let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
        let h = (r1 * r1 - a * a).max(0.0).sqrt();

        let ux = dx / d;
        let uy = dy / d;
        // Exact intersection points P1 (upper-left) and P2 (lower-right).
        let p1x = a * ux + h * uy;
        let p1y = a * uy - h * ux;
        let p2x = a * ux - h * uy;
        let p2y = a * uy + h * ux;

        let mut pts = Vec::with_capacity(32);
        let (sin_r, cos_r) = rotation_rad.sin_cos();
        let rot = |x: f32, y: f32| -> Pos2 {
            pos2(
                center.x + x * cos_r - y * sin_r,
                center.y + x * sin_r + y * cos_r,
            )
        };

        // Outer long arc from P1 counter-clockwise (through bottom-left) to P2.
        let a1_start = p1y.atan2(p1x);
        let mut a1_end = p2y.atan2(p2x);
        if a1_end > a1_start {
            a1_end -= 2.0 * PI;
        }
        let outer_steps = 18;
        for i in 0..=outer_steps {
            let t = i as f32 / outer_steps as f32;
            let ang = a1_start + (a1_end - a1_start) * t;
            pts.push(rot(ang.cos() * r1, ang.sin() * r1));
        }

        // Inner concave arc from P2 back to P1 around C2.
        let a2_start = (p2y - dy).atan2(p2x - dx);
        let mut a2_end = (p1y - dy).atan2(p1x - dx);
        if a2_end < a2_start {
            a2_end += 2.0 * PI;
        }
        let inner_steps = 12;
        for i in 1..inner_steps {
            let t = i as f32 / inner_steps as f32;
            let ang = a2_start + (a2_end - a2_start) * t;
            pts.push(rot(dx + ang.cos() * r2, dy + ang.sin() * r2));
        }

        painter.add(Shape::closed_line(pts, stroke));
    }
}
