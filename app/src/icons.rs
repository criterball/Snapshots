//! Icons drawn with lines and circles: the bundled fonts lack ← ⋮ and similar symbols on Android.

use egui::{Color32, Painter, Pos2, Rect, Sense, Stroke, Vec2, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Back,
    Close,
    Menu,
    Share,
    Rename,
    Copy,
    Move,
    Rotate,
    Crop,
    Delete,
    Info,
}

pub fn paint(p: &Painter, icon: Icon, c: Pos2, s: f32, col: Color32) {
    let w = (s * 0.1).max(1.8);
    let st = Stroke::new(w, col);
    let v = |x: f32, y: f32| c + vec2(x * s, y * s);
    match icon {
        Icon::Back => {
            p.line_segment([v(-0.4, 0.0), v(0.42, 0.0)], st);
            p.line_segment([v(-0.4, 0.0), v(-0.05, -0.36)], st);
            p.line_segment([v(-0.4, 0.0), v(-0.05, 0.36)], st);
        }
        Icon::Close => {
            p.line_segment([v(-0.33, -0.33), v(0.33, 0.33)], st);
            p.line_segment([v(-0.33, 0.33), v(0.33, -0.33)], st);
        }
        Icon::Menu => {
            for y in [-0.32, 0.0, 0.32] {
                p.circle_filled(v(0.0, y), w * 1.15, col);
            }
        }
        Icon::Share => {
            let (a, b, d) = (v(0.28, -0.32), v(-0.28, 0.0), v(0.28, 0.32));
            p.line_segment([a, b], st);
            p.line_segment([b, d], st);
            for q in [a, b, d] {
                p.circle_filled(q, s * 0.12, col);
            }
        }
        Icon::Rename => {
            p.line_segment([v(-0.3, 0.3), v(0.25, -0.25)], Stroke::new(w * 2.2, col));
            p.line_segment([v(-0.42, 0.42), v(-0.3, 0.3)], Stroke::new(w, col));
            p.line_segment([v(-0.45, 0.45), v(0.45, 0.45)], Stroke::new(w * 0.8, col));
        }
        Icon::Copy => {
            p.rect_stroke(Rect::from_min_max(v(-0.38, -0.2), v(0.18, 0.42)), s * 0.06, st, egui::StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(v(-0.18, -0.42), v(0.38, 0.2)), s * 0.06, st, egui::StrokeKind::Middle);
        }
        Icon::Move => {
            // A folder with an arrow going in.
            p.line_segment([v(-0.45, -0.3), v(-0.15, -0.3)], st);
            p.line_segment([v(-0.15, -0.3), v(-0.05, -0.2)], st);
            p.rect_stroke(Rect::from_min_max(v(-0.45, -0.2), v(0.45, 0.38)), s * 0.05, st, egui::StrokeKind::Middle);
            p.line_segment([v(-0.22, 0.09), v(0.2, 0.09)], st);
            p.line_segment([v(0.2, 0.09), v(0.06, -0.04)], st);
            p.line_segment([v(0.2, 0.09), v(0.06, 0.22)], st);
        }
        Icon::Rotate => {
            let r = s * 0.34;
            let pts: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let a = -1.2 + i as f32 / 24.0 * 4.6;
                    c + Vec2::angled(a) * r
                })
                .collect();
            let end = *pts.last().unwrap();
            p.add(egui::Shape::line(pts, st));
            let a = -1.2 + 4.6;
            let tip = end + Vec2::angled(a + std::f32::consts::FRAC_PI_2) * s * 0.02;
            p.line_segment([tip, tip + Vec2::angled(a - 0.4) * s * 0.22], st);
            p.line_segment([tip, tip + Vec2::angled(a + 2.0) * s * 0.22], st);
        }
        Icon::Crop => {
            // Two overlapping corner brackets.
            p.add(egui::Shape::line(vec![v(-0.24, -0.45), v(-0.24, 0.24), v(0.45, 0.24)], st));
            p.add(egui::Shape::line(vec![v(-0.45, -0.24), v(0.24, -0.24), v(0.24, 0.45)], st));
        }
        Icon::Delete => {
            p.line_segment([v(-0.4, -0.28), v(0.4, -0.28)], st);
            p.line_segment([v(-0.12, -0.4), v(0.12, -0.4)], st);
            let body = [v(-0.3, -0.28), v(-0.24, 0.42), v(0.24, 0.42), v(0.3, -0.28)];
            p.add(egui::Shape::line(body.to_vec(), st));
            p.line_segment([v(-0.08, -0.12), v(-0.08, 0.28)], Stroke::new(w * 0.8, col));
            p.line_segment([v(0.08, -0.12), v(0.08, 0.28)], Stroke::new(w * 0.8, col));
        }
        Icon::Info => {
            p.circle_stroke(c, s * 0.42, st);
            p.circle_filled(v(0.0, -0.2), w * 0.9, col);
            p.line_segment([v(0.0, -0.05), v(0.0, 0.25)], st);
        }
    }
}

/// A frameless icon button (48 x 46 points).
pub fn button(ui: &mut egui::Ui, icon: Icon) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(48.0, 46.0), Sense::click());
    if resp.is_pointer_button_down_on() || resp.hovered() {
        ui.painter().rect_filled(r.shrink(3.0), 10.0, Color32::from_white_alpha(18));
    }
    paint(ui.painter(), icon, r.center(), 24.0, crate::TEXT);
    resp
}
