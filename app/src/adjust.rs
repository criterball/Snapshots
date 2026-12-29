//! Tools > Adjust colours: brightness, contrast, colour strength and warmth, plus Black & white and
//! Negative. All of it together is one colour matrix, used for the preview here and by
//! `Bridge.adjust` for the full-size picture, so the saved file looks like the preview.

use crate::media::{self, Item};
use crate::viewer::{SaveAsk, Viewer, best, fit, save_question};
use crate::{ACCENT, App, DIM, RAISED, ops, plat};
use egui::{Color32, Rect, RichText, Sense, TextureHandle, pos2, vec2};
use std::sync::mpsc::{Receiver, TryRecvError};

/// Three rows (red, green, blue out) of: red, green, blue in, plus an offset (0..255).
pub type Matrix = [f32; 12];

/// What is set. The sliders go from -100 to 100; 0 changes nothing.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Look {
    pub brightness: i32,
    pub contrast: i32,
    pub colour: i32,
    pub warmth: i32,
    pub bw: bool,
    pub negative: bool,
}

/// `a` first, then `b`.
fn then(a: Matrix, b: Matrix) -> Matrix {
    let mut m = [0.0; 12];
    for r in 0..3 {
        for c in 0..4 {
            m[r * 4 + c] = (0..3).map(|k| b[r * 4 + k] * a[k * 4 + c]).sum::<f32>() + if c == 3 { b[r * 4 + 3] } else { 0.0 };
        }
    }
    m
}

/// Each colour on its own: times `k`, plus `add`.
fn scale(k: [f32; 3], add: f32) -> Matrix {
    [k[0], 0.0, 0.0, add, 0.0, k[1], 0.0, add, 0.0, 0.0, k[2], add]
}

impl Look {
    pub fn is_plain(&self) -> bool {
        // Colour strength does nothing to a black and white picture, but that is a change anyway.
        *self == Look::default()
    }

    pub fn matrix(&self) -> Matrix {
        let part = |v: i32| v.clamp(-100, 100) as f32 / 100.0;
        // Colour strength: 0 = grey, 1 = as it is, 2 = twice as strong.
        let s = if self.bw { 0.0 } else { 1.0 + part(self.colour) };
        let l = [0.299 * (1.0 - s), 0.587 * (1.0 - s), 0.114 * (1.0 - s)];
        let mut m = [l[0] + s, l[1], l[2], 0.0, l[0], l[1] + s, l[2], 0.0, l[0], l[1], l[2] + s, 0.0];
        // Warmth after black and white, so the two together give a brown (or blue) tint.
        let w = part(self.warmth);
        m = then(m, scale([1.0 + 0.22 * w, 1.0 + 0.03 * w, 1.0 - 0.28 * w], 0.0));
        let b = part(self.brightness);
        m = then(m, scale([1.0 + 0.45 * b; 3], 28.0 * b));
        let c = part(self.contrast);
        let k = if c > 0.0 { 1.0 + c } else { 1.0 + 0.7 * c };
        m = then(m, scale([k; 3], 127.5 * (1.0 - k)));
        if self.negative {
            m = then(m, scale([-1.0; 3], 255.0));
        }
        m
    }
}

/// Changes RGBA pixels in place (the see-through part stays as it is).
pub fn apply(m: &Matrix, rgba: &mut [u8]) {
    for p in rgba.chunks_exact_mut(4) {
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        for k in 0..3 {
            let v = m[k * 4] * r + m[k * 4 + 1] * g + m[k * 4 + 2] * b + m[k * 4 + 3];
            p[k] = (v + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
}

/// Adjusting the picture shown in the viewer.
pub struct Adjust {
    pub id: i64,
    pub look: Look,
    /// The "save as new / replace" question is showing.
    pub asking: bool,
    rx: Option<Receiver<Option<plat::Pixels>>>,
    src: Option<plat::Pixels>,
    failed: bool,
    tex: Option<TextureHandle>,
    shown: Option<Look>,
}

/// Longest side of the preview: small enough to follow the finger on slow tablets.
const PREVIEW: u32 = 1280;

impl Adjust {
    pub fn new(ctx: &egui::Context, item: &Item, look: Look) -> Adjust {
        let (tx, rx) = std::sync::mpsc::channel();
        let (ctx, item2) = (ctx.clone(), item.clone());
        std::thread::spawn(move || {
            let _ = tx.send(plat::full(&item2, PREVIEW, PREVIEW));
            ctx.request_repaint();
        });
        Adjust { id: item.id, look, asking: false, rx: Some(rx), src: None, failed: false, tex: None, shown: None }
    }

    /// The preview is on screen (test driver).
    pub fn ready(&self) -> bool {
        self.failed || self.shown == Some(self.look)
    }

    fn update(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(p) => {
                    self.failed = p.is_none();
                    self.src = p;
                    self.rx = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.failed = true;
                    self.rx = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let Some(src) = &self.src else { return };
        if self.shown == Some(self.look) {
            return;
        }
        let mut px = src.rgba.clone();
        apply(&self.look.matrix(), &mut px);
        let img = egui::ColorImage::from_rgba_unmultiplied([src.w, src.h], &px);
        match &mut self.tex {
            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
            None => self.tex = Some(ctx.load_texture("adjust", img, egui::TextureOptions::LINEAR)),
        }
        self.shown = Some(self.look);
    }
}

/// One slider row: name, slider, value. Close to the middle it snaps to 0.
fn row(ui: &mut egui::Ui, name: &str, v: &mut i32, on: bool) {
    ui.add_enabled_ui(on, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized(vec2(86.0, 40.0), egui::Label::new(RichText::new(name).size(14.5)).halign(egui::Align::Min));
            ui.spacing_mut().slider_width = (ui.available_width() - 48.0).max(80.0);
            if ui.add(egui::Slider::new(v, -100..=100).show_value(false)).changed() && v.abs() <= 4 {
                *v = 0;
            }
            let txt = if *v > 0 { format!("+{v}") } else { v.to_string() };
            ui.label(RichText::new(txt).size(14.0).color(DIM));
        });
    });
}

/// The adjusting screen: the picture with the sliders under it (beside it when the screen is wide).
pub fn screen(app: &mut App, ui: &mut egui::Ui, v: &mut Viewer, item: &Item, area: Rect) -> bool {
    let ctx = ui.ctx().clone();
    let [top, bottom, left, right] = crate::system_bars(&ctx);
    let a = v.adjust.as_mut().unwrap();
    a.update(&ctx);

    let top_r = Rect::from_min_max(area.min, pos2(area.right(), area.top() + top + 64.0));
    let side = area.width() > area.height();
    let panel = if side {
        Rect::from_min_max(pos2(area.right() - right - 340.0, top_r.bottom()), area.max)
    } else {
        Rect::from_min_max(pos2(area.left(), area.bottom() - bottom - 296.0), area.max)
    };
    let space = if side {
        Rect::from_min_max(pos2(area.left() + left + 10.0, top_r.bottom() + 10.0), pos2(panel.left() - 10.0, area.bottom() - bottom - 10.0))
    } else {
        Rect::from_min_max(pos2(area.left() + left + 10.0, top_r.bottom() + 10.0), pos2(area.right() - right - 10.0, panel.top() - 10.0))
    };

    // ---------------------------------------------------------------- the picture
    let hold = ui.interact(space, ui.scope_id().with("adjust_pic"), Sense::click_and_drag()).is_pointer_button_down_on();
    let preview = a.tex.as_ref().filter(|_| !hold).map(|t| (t.id(), t.size_vec2()));
    match preview.or_else(|| best(app, item, 1.0)) {
        Some((tex, size)) => {
            let r = fit(size, space, 1.0, space.center());
            egui::Image::new((tex, r.size())).paint_at(ui, r);
        }
        None if a.failed => {}
        None => {
            ui.put(Rect::from_center_size(space.center(), vec2(40.0, 40.0)), egui::Spinner::new().size(32.0));
        }
    }
    if a.failed {
        crate::viewer::pill(ui, space.center(), "This picture can't be read");
    } else if hold {
        crate::viewer::pill(ui, pos2(space.center().x, space.top() + 24.0), "Original");
    }

    // ---------------------------------------------------------------- bars
    let p = ui.painter();
    p.rect_filled(top_r, 0.0, Color32::from_black_alpha(170));
    p.rect_filled(panel, 0.0, crate::SURFACE);
    let mut cancel = false;
    let inner = Rect::from_min_max(pos2(area.left() + left + 6.0, area.top() + top + 4.0), pos2(area.right() - right - 12.0, top_r.bottom() - 4.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        if crate::icons::button(ui, crate::icons::Icon::Close).clicked() {
            cancel = true;
        }
        ui.label(RichText::new("Adjust colours").size(18.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new("Hold picture: original").size(13.0).color(DIM)).truncate());
        });
    });
    let rows = Rect::from_min_max(
        pos2(panel.left() + if side { 14.0 } else { left + 14.0 }, panel.top() + 10.0),
        pos2(area.right() - right - 14.0, area.bottom() - bottom - 6.0),
    );
    // On a wide upright tablet: not wider than is handy, in the middle.
    let rows = Rect::from_center_size(rows.center(), vec2(rows.width().min(560.0), rows.height()));
    let ready = a.src.is_some();
    ui.scope_builder(egui::UiBuilder::new().max_rect(rows).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
        // Scrolls only where it doesn't fit (a phone on its side).
        egui::ScrollArea::vertical().show(ui, |ui| {
            let half = (ui.available_width() - 8.0) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (name, on) in [("Black & white", &mut a.look.bw), ("Negative", &mut a.look.negative)] {
                    let b = egui::Button::new(RichText::new(name).size(15.0)).fill(if *on { ACCENT.linear_multiply(0.55) } else { RAISED });
                    if ui.add(b.min_size(vec2(half, 42.0))).clicked() {
                        *on = !*on;
                    }
                }
            });
            ui.spacing_mut().item_spacing.y = 4.0;
            row(ui, "Brightness", &mut a.look.brightness, true);
            row(ui, "Contrast", &mut a.look.contrast, true);
            row(ui, "Saturation", &mut a.look.colour, !a.look.bw);
            row(ui, "Warmth", &mut a.look.warmth, true);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(egui::Button::new("Reset").min_size(vec2(half, 46.0))).clicked() {
                    a.look = Look::default();
                }
                let b = egui::Button::new(RichText::new("Save…").strong().color(Color32::WHITE)).fill(ACCENT).min_size(vec2(half, 46.0));
                if ui.add_enabled(ready && !a.look.is_plain(), b).clicked() {
                    a.asking = true;
                }
            });
        });
    });
    if cancel {
        v.adjust = None;
        return true;
    }

    // ---------------------------------------------------------------- save: new copy or replace
    if a.asking {
        let ask = SaveAsk { title: "Save the adjusted picture", sub: media::folder_name(&item.path), warn: None, word: "adjusted" };
        match save_question(&ctx, item, ask) {
            Some(Some(replace)) => {
                let m = a.look.matrix();
                v.adjust = None;
                ops::adjust(app, item.clone(), m, replace);
            }
            Some(None) => a.asking = false,
            None => {}
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(l: Look, c: [u8; 3]) -> [u8; 3] {
        let mut p = [c[0], c[1], c[2], 77];
        apply(&l.matrix(), &mut p);
        assert_eq!(p[3], 77, "the see-through part must stay");
        [p[0], p[1], p[2]]
    }

    #[test]
    fn plain_changes_nothing() {
        for c in [[0, 0, 0], [255, 255, 255], [12, 200, 99], [255, 0, 1]] {
            assert_eq!(one(Look::default(), c), c);
        }
    }

    #[test]
    fn negative_and_black_white() {
        let neg = Look { negative: true, ..Default::default() };
        assert_eq!(one(neg, [0, 255, 40]), [255, 0, 215]);
        let bw = Look { bw: true, ..Default::default() };
        assert_eq!(one(bw, [255, 0, 0]), [76, 76, 76]);
        assert_eq!(one(bw, [255, 255, 255]), [255, 255, 255]);
        assert_eq!(one(Look { bw: true, negative: true, ..Default::default() }, [255, 0, 0]), [179, 179, 179]);
        // No colour strength at all is the same as black and white; the slider then does nothing.
        assert_eq!(one(Look { colour: -100, ..Default::default() }, [10, 90, 200]), one(Look { bw: true, colour: 60, ..Default::default() }, [10, 90, 200]));
    }

    #[test]
    fn sliders_go_the_right_way() {
        let c = [90, 120, 160];
        let sum = |c: [u8; 3]| c.iter().map(|&x| x as i32).sum::<i32>();
        assert!(sum(one(Look { brightness: 50, ..Default::default() }, c)) > sum(c));
        assert!(sum(one(Look { brightness: -50, ..Default::default() }, c)) < sum(c));
        let hi = Look { contrast: 50, ..Default::default() };
        assert!(one(hi, [60, 60, 60])[0] < 60 && one(hi, [200, 200, 200])[0] > 200);
        let strong = one(Look { colour: 50, ..Default::default() }, c);
        assert!(strong[2] - strong[0] > c[2] - c[0]);
        let warm = one(Look { warmth: 50, ..Default::default() }, c);
        assert!(warm[0] > c[0] && warm[2] < c[2]);
    }
}
