//! Full-screen viewer. Swipe left / right: next / previous. Swipe up / down: next / previous
//! folder (or year; in the Timeline, month). Pinch or double-tap to zoom; pinch in at normal size
//! to go back to the grid (folder, year or Timeline). Tap: show or hide the buttons. Tools: crop and
//! colours (adjust.rs). Crop: drag the corners, edges or the
//! middle of the box, then save as a new copy or over the original. Videos start at once (first frame shown while the player gets ready).

use crate::adjust::{self, Adjust, Look};
use crate::loader::Kind;
use crate::media::{self, Group, Item, View};
use crate::video::Video;
use crate::{ACCENT, App, DANGER, DIM, RAISED, Screen, ops, plat};
use egui::{Color32, Rect, RichText, Sense, Vec2, pos2, vec2};

pub struct Viewer {
    pub lists: Vec<Group>,
    pub g: usize,
    pub pos: usize,
    /// Timeline: where each month starts in the single list (up / down jumps between them).
    sections: Vec<(String, usize)>,
    pub came_from: Screen,
    pub view: View,
    pub dirty: bool,
    cur_id: i64,
    cur_path: String,
    off: Vec2,
    axis: Option<bool>,
    zoom: f32,
    pan: Vec2,
    pinching: bool,
    pinch_from_full: bool,
    pub chrome: bool,
    tap_at: Option<f64>,
    banner: Option<(String, f64)>,
    pub video: Option<Video>,
    video_id: i64,
    screen_on: bool,
    last_t: f64,
    /// Cropping the picture shown (the normal swipes and buttons are off meanwhile).
    pub crop: Option<Crop>,
    /// Adjusting its colours (the same).
    pub adjust: Option<Adjust>,
    /// The Tools menu is open (above the buttons).
    pub tools: bool,
}

/// The crop box, as parts (0..1) of the upright picture.
pub struct Crop {
    id: i64,
    pub r: Rect,
    ratio: usize,
    grab: Option<Grab>,
    /// The "save as new / replace" question is showing.
    pub asking: bool,
}

#[derive(Clone, Copy)]
enum Grab {
    /// 0 top left, 1 top right, 2 bottom right, 3 bottom left.
    Corner(u8),
    /// 0 left, 1 top, 2 right, 3 bottom.
    Edge(u8),
    Move,
}

const RATIOS: [&str; 5] = ["Free", "Original", "Square", "4:3", "16:9"];

impl Crop {
    fn new(id: i64) -> Crop {
        Crop { id, r: Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ratio: 0, grab: None, asking: false }
    }
    /// Width / height the box must keep (picture `pw` x `ph`), None for Free.
    fn aspect(&self, pw: f32, ph: f32) -> Option<f32> {
        let tall = ph > pw;
        let turn = |a: f32| if tall { 1.0 / a } else { a };
        match self.ratio {
            1 => Some(pw / ph),
            2 => Some(1.0),
            3 => Some(turn(4.0 / 3.0)),
            4 => Some(turn(16.0 / 9.0)),
            _ => None,
        }
    }
    /// The crop as left, top, right, bottom.
    pub fn parts(&self) -> [f32; 4] {
        [self.r.min.x, self.r.min.y, self.r.max.x, self.r.max.y]
    }
}

impl Viewer {
    pub fn new(lists: Vec<Group>, g: usize, pos: usize, came_from: Screen, view: View) -> Viewer {
        let mut v = Viewer {
            lists,
            g,
            pos,
            sections: Vec::new(),
            came_from,
            view,
            dirty: false,
            cur_id: 0,
            cur_path: String::new(),
            off: Vec2::ZERO,
            axis: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            pinching: false,
            pinch_from_full: false,
            chrome: false,
            tap_at: None,
            banner: None,
            video: None,
            video_id: 0,
            screen_on: false,
            last_t: 0.0,
            crop: None,
            adjust: None,
            tools: false,
        };
        v.flatten();
        v
    }

    /// Timeline: one list of everything, months as sections.
    fn flatten(&mut self) {
        if self.view != View::All || self.lists.len() <= 1 && !self.sections.is_empty() {
            return;
        }
        let mut items = Vec::new();
        self.sections.clear();
        for g in &self.lists {
            self.sections.push((g.title.clone(), items.len()));
            items.extend_from_slice(&g.items);
        }
        self.lists = vec![Group { key: "all".into(), title: "Timeline".into(), sub: String::new(), items }];
        self.g = 0;
    }

    fn list(&self) -> &[u32] {
        self.lists.get(self.g).map(|g| g.items.as_slice()).unwrap_or(&[])
    }

    pub fn current(&self) -> Option<u32> {
        self.list().get(self.pos).copied()
    }

    /// A video is playing (for the Keep awake setting).
    pub fn playing(&self) -> bool {
        self.screen_on && self.video.is_some()
    }

    pub fn current_id(&self) -> Option<i64> {
        if self.cur_id != 0 { Some(self.cur_id) } else { None }
    }

    /// After the library changed (delete, move, rescan): same item if it's still there.
    fn relist(&mut self, app: &App) {
        self.dirty = false;
        let key = self.lists.get(self.g).map(|g| g.key.clone()).unwrap_or_default();
        self.lists = media::groups(&app.lib, self.view, app.s.filter);
        self.sections.clear();
        self.flatten();
        let find = |v: &Viewer, f: &dyn Fn(&Item) -> bool| -> Option<(usize, usize)> {
            for (gi, g) in v.lists.iter().enumerate() {
                if let Some(p) = g.items.iter().position(|&n| f(&app.lib[n as usize])) {
                    return Some((gi, p));
                }
            }
            None
        };
        let id = self.cur_id;
        let path = self.cur_path.clone();
        if let Some((g, p)) = find(self, &|i| i.id == id).or_else(|| find(self, &|i| i.path == path)) {
            self.g = g;
            self.pos = p;
        } else if let Some(g) = self.lists.iter().position(|g| g.key == key) {
            self.g = g;
            self.pos = self.pos.min(self.lists[g].items.len().saturating_sub(1));
        } else {
            self.g = self.g.min(self.lists.len().saturating_sub(1));
            self.pos = 0;
        }
    }

    fn step(&mut self, d: i32) -> bool {
        let n = self.list().len() as i64;
        let p = self.pos as i64 + d as i64;
        if p < 0 || p >= n {
            return false;
        }
        self.pos = p as usize;
        self.reset_zoom();
        true
    }

    /// Next / previous folder, year or (Timeline) month.
    fn group_step(&mut self, d: i32, now: f64) -> bool {
        if !self.sections.is_empty() {
            let cur = self.sections.iter().rposition(|(_, s)| *s <= self.pos).unwrap_or(0) as i64;
            let to = cur + d as i64;
            if to < 0 || to >= self.sections.len() as i64 {
                return false;
            }
            let (title, start) = self.sections[to as usize].clone();
            self.pos = start;
            self.banner = Some((title, now + 1.6));
        } else {
            let to = self.g as i64 + d as i64;
            if to < 0 || to >= self.lists.len() as i64 {
                return false;
            }
            self.g = to as usize;
            self.pos = 0;
            let g = &self.lists[self.g];
            self.banner = Some((format!("{}  ·  {}", g.title, g.items.len()), now + 1.6));
        }
        self.reset_zoom();
        true
    }

    fn reset_zoom(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
    }

    fn back_label(&self) -> String {
        if !self.sections.is_empty() {
            "the Timeline".into()
        } else {
            match self.leave_to() {
                Screen::Group(_) => self.group_label(),
                _ => "the list".into(),
            }
        }
    }

    fn can_group(&self, d: i32) -> bool {
        if !self.sections.is_empty() {
            let cur = self.sections.iter().rposition(|(_, s)| *s <= self.pos).unwrap_or(0) as i64 + d as i64;
            cur >= 0 && cur < self.sections.len() as i64
        } else {
            let to = self.g as i64 + d as i64;
            to >= 0 && to < self.lists.len() as i64
        }
    }

    fn group_label(&self) -> String {
        if !self.sections.is_empty() {
            let cur = self.sections.iter().rposition(|(_, s)| *s <= self.pos).unwrap_or(0);
            self.sections.get(cur).map(|s| s.0.clone()).unwrap_or_default()
        } else {
            self.lists.get(self.g).map(|g| g.title.clone()).unwrap_or_default()
        }
    }

    /// Where Back goes: the grid of the folder / year now shown (it may differ from the one
    /// the viewer was opened from after swiping up / down).
    pub fn leave_to(&self) -> Screen {
        match &self.came_from {
            Screen::Group(_) if self.sections.is_empty() => match self.lists.get(self.g) {
                Some(g) => Screen::Group(g.key.clone()),
                None => self.came_from.clone(),
            },
            s => s.clone(),
        }
    }

    /// Test driver hooks.
    pub fn drive_step(&mut self, d: i32) -> bool {
        self.step(d)
    }
    pub fn drive_group(&mut self, d: i32, now: f64) -> bool {
        self.group_step(d, now)
    }
    pub fn drive_zoom(&mut self, z: f32) {
        self.zoom = z;
    }
    /// Starts cropping the picture shown with the box at `r` (left, top, right, bottom).
    pub fn drive_crop(&mut self, id: i64, r: [f32; 4], ratio: usize, asking: bool) {
        let mut c = Crop::new(id);
        c.r = Rect::from_min_max(pos2(r[0], r[1]), pos2(r[2], r[3]));
        c.ratio = ratio;
        c.asking = asking;
        self.chrome = false;
        self.reset_zoom();
        self.crop = Some(c);
    }
    /// Starts adjusting the picture shown.
    pub fn start_adjust(&mut self, ctx: &egui::Context, item: &Item, look: Look) {
        self.reset_zoom();
        self.chrome = false;
        self.tools = false;
        self.crop = None;
        self.adjust = Some(Adjust::new(ctx, item, look));
    }
    /// Back while a tool is in use: closes the question, else the tool or the Tools menu.
    /// False if there was none.
    pub fn tool_back(&mut self) -> bool {
        if self.tools {
            self.tools = false;
            return true;
        }
        if let Some(a) = &mut self.adjust {
            if a.asking { a.asking = false } else { self.adjust = None }
            return true;
        }
        match &mut self.crop {
            Some(c) if c.asking => c.asking = false,
            Some(_) => self.crop = None,
            None => return false,
        }
        true
    }
    /// As if two fingers pinched the picture down to `z` and were lifted.
    pub fn drive_pinch(&mut self, z: f32) {
        self.zoom = z;
        self.pinching = true;
        self.pinch_from_full = true;
    }
}

/// Pinching in at normal size shrinks the picture down to this...
const PINCH_MIN: f32 = 0.45;
/// ...and letting go below this goes back to the grid.
const PINCH_CLOSE: f32 = 0.85;

/// Where a picture of `size` goes inside `area` at `zoom`.
pub fn fit(size: Vec2, area: Rect, zoom: f32, center: egui::Pos2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return Rect::from_center_size(center, area.size() * 0.5);
    }
    let k = (area.width() / size.x).min(area.height() / size.y) * zoom;
    Rect::from_center_size(center, size * k)
}

/// The best picture of `item` there is right now (screen size, else the thumbnail), asking for more.
pub fn best(app: &mut App, item: &Item, zoom: f32) -> Option<(egui::TextureId, Vec2)> {
    if zoom > 1.4 && !item.video {
        if let Some(t) = app.loader.get(item, Kind::Big) {
            return Some((t.id(), t.size_vec2()));
        }
    }
    if let Some(t) = app.loader.get(item, Kind::Screen) {
        return Some((t.id(), t.size_vec2()));
    }
    app.loader.get(item, Kind::Thumb).map(|t| (t.id(), t.size_vec2()))
}

fn paint(app: &mut App, ui: &egui::Ui, item: &Item, area: Rect, center: egui::Pos2, zoom: f32) -> Option<Rect> {
    let (tex, size) = best(app, item, zoom)?;
    let r = fit(size, area, zoom, center);
    egui::Image::new((tex, r.size())).paint_at(ui, r);
    Some(r)
}

pub fn screen(app: &mut App, ui: &mut egui::Ui) {
    let Some(mut v) = app.viewer.take() else {
        app.go(Screen::Home);
        return;
    };
    if v.dirty {
        v.relist(app);
    }
    if v.current().is_none() {
        // Nothing left (all deleted or moved away).
        stop_video(&mut v);
        app.reveal = None;
        let to = v.came_from.clone();
        app.go(to);
        return;
    }
    let keep = egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ui, |ui| body(app, ui, &mut v)).inner;
    if keep && app.screen == Screen::Viewer {
        app.viewer = Some(v);
    } else {
        stop_video(&mut v);
        if app.screen == Screen::Viewer {
            app.viewer = Some(v);
        }
    }
}

fn stop_video(v: &mut Viewer) {
    v.video = None;
    v.video_id = 0;
    v.screen_on = false;
}

fn body(app: &mut App, ui: &mut egui::Ui, v: &mut Viewer) -> bool {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let dt = if v.last_t > 0.0 { (now - v.last_t).clamp(0.0, 0.1) as f32 } else { 0.016 };
    v.last_t = now;
    let area = ui.max_rect();
    let (w, h) = (area.width(), area.height());
    let cur_n = v.current().unwrap();
    let item = app.item(cur_n).clone();
    v.cur_id = item.id;
    v.cur_path = item.path.clone();
    if v.crop.as_ref().is_some_and(|c| c.id != item.id || item.video) {
        v.crop = None;
    }
    if v.crop.is_some() {
        return crop_screen(app, ui, v, &item, area);
    }
    if v.adjust.as_ref().is_some_and(|a| a.id != item.id || item.video) {
        v.adjust = None;
    }
    if v.adjust.is_some() {
        return adjust::screen(app, ui, v, &item, area);
    }
    if !v.chrome || item.video {
        v.tools = false;
    }

    // ---------------------------------------------------------------- input
    let resp = ui.interact(area, ui.scope_id().with("viewer"), Sense::click_and_drag());
    let multi = ctx.input(|i| i.multi_touch());
    let wheel_zoom = ctx.input(|i| i.zoom_delta());
    if let Some(mt) = multi.filter(|m| m.num_touches >= 2) {
        let old = v.zoom;
        if !v.pinching {
            // Shrinking below full size (to go back to the grid) only when the pinch starts
            // at full size, not when zooming out of a zoomed-in picture.
            v.pinch_from_full = old <= 1.01;
        }
        let min = if v.pinch_from_full { PINCH_MIN } else { 1.0 };
        let new = (old * mt.zoom_delta).clamp(min, 8.0);
        let p = mt.center_pos - area.center();
        v.pan = p - (p - v.pan) * (new / old) + mt.translation_delta;
        v.zoom = new;
        v.off = Vec2::ZERO;
        v.axis = None;
        v.pinching = true;
    } else if (wheel_zoom - 1.0).abs() > 0.001 {
        v.zoom = (v.zoom * wheel_zoom).clamp(1.0, 8.0);
    } else if resp.dragged() {
        let d = resp.drag_delta();
        if v.zoom > 1.01 {
            v.pan += d;
        } else if v.zoom < 0.999 {
            // Spring-back from a pinch in: no swiping meanwhile.
        } else {
            v.off += d;
            if v.axis.is_none() && v.off.length() > 14.0 {
                v.axis = Some(v.off.x.abs() > v.off.y.abs());
            }
            match v.axis {
                Some(true) => v.off.y = 0.0,
                Some(false) => v.off.x = 0.0,
                None => {}
            }
        }
    }
    // Fingers lifted after pinching in: back to the grid, or spring back to full size.
    if multi.is_none_or(|m| m.num_touches < 2) {
        if v.pinching && v.zoom < PINCH_CLOSE {
            v.pinching = false;
            app.reveal = Some(item.id);
            app.go(v.leave_to());
            ctx.request_repaint();
            return false;
        }
        v.pinching = false;
        if v.zoom < 1.0 {
            v.zoom += (1.0 - v.zoom) * (1.0 - (-dt * 16.0).exp());
            if v.zoom > 0.995 {
                v.zoom = 1.0;
                v.pan = Vec2::ZERO;
            }
            ctx.request_repaint();
        }
    }
    if resp.drag_stopped() && v.zoom <= 1.01 {
        let vel = ctx.input(|i| i.pointer.velocity());
        match v.axis {
            Some(true) => {
                if (v.off.x < -w * 0.18 || vel.x < -700.0) && v.step(1) {
                    v.off.x += w;
                } else if (v.off.x > w * 0.18 || vel.x > 700.0) && v.step(-1) {
                    v.off.x -= w;
                }
            }
            Some(false) => {
                // Finger up = next folder (like scrolling on), down = previous.
                if (v.off.y < -h * 0.12 || vel.y < -700.0) && v.group_step(1, now) {
                    v.off.y += h;
                } else if (v.off.y > h * 0.12 || vel.y > 700.0) && v.group_step(-1, now) {
                    v.off.y -= h;
                }
            }
            None => {}
        }
        v.axis = None;
    }
    // Keys (desktop, keyboards).
    ctx.input(|i| {
        if i.key_pressed(egui::Key::ArrowRight) && v.step(1) {
            v.off.x = w * 0.3;
        }
        if i.key_pressed(egui::Key::ArrowLeft) && v.step(-1) {
            v.off.x = -w * 0.3;
        }
        if i.key_pressed(egui::Key::ArrowDown) && v.group_step(1, now) {
            v.off.y = h * 0.3;
        }
        if i.key_pressed(egui::Key::ArrowUp) && v.group_step(-1, now) {
            v.off.y = -h * 0.3;
        }
    });
    if resp.double_clicked() {
        v.tap_at = None;
        if v.zoom > 1.01 {
            v.reset_zoom();
        } else if let Some(p) = resp.interact_pointer_pos() {
            v.zoom = 2.5;
            v.pan = -(p - area.center()) * 1.5;
        }
    } else if resp.clicked() {
        v.tap_at = Some(now);
    }
    if let Some(t) = v.tap_at {
        if now - t > 0.28 {
            v.tap_at = None;
            v.chrome = !v.chrome;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }
    // Settle the swipe offset.
    if !resp.dragged() {
        let k = (-dt * 14.0).exp();
        v.off *= k;
        if v.off.length() < 0.5 {
            v.off = Vec2::ZERO;
        } else {
            ctx.request_repaint();
        }
    }

    // The item may have changed above.
    let cur_n = v.current().unwrap();
    let item = app.item(cur_n).clone();
    let has_next = v.pos + 1 < v.list().len();
    let has_prev = v.pos > 0;
    // Pulling past the ends: a little give, no more.
    let mut off = v.off;
    if (off.x < 0.0 && !has_next) || (off.x > 0.0 && !has_prev) {
        off.x *= 0.3;
    }
    if (off.y < 0.0 && !v.can_group(1)) || (off.y > 0.0 && !v.can_group(-1)) {
        off.y *= 0.3;
    }

    // ---------------------------------------------------------------- pictures
    let center = area.center() + off;
    let zoom = v.zoom;
    let shown = paint(app, ui, &item, area, center + v.pan, zoom);
    if v.pinching && zoom < 1.0 {
        let txt = if zoom < PINCH_CLOSE { format!("Let go: back to {}", v.back_label()) } else { "Pinch in to go back".to_string() };
        pill(ui, pos2(area.center().x, area.bottom() - 90.0), &txt);
    }
    if shown.is_none() && !item.video {
        ui.painter().add(egui::Shape::Noop);
        ui.put(Rect::from_center_size(center, vec2(40.0, 40.0)), egui::Spinner::new().size(32.0));
    }
    // Keep the pan inside the picture.
    if let Some(r) = shown {
        let max = ((r.size() - area.size()) / 2.0).max(Vec2::ZERO);
        v.pan = v.pan.clamp(-max, max);
    }
    if off.x < -0.5 && has_next {
        let n = v.list()[v.pos + 1];
        let it = app.item(n).clone();
        paint(app, ui, &it, area, center + vec2(w, 0.0), 1.0);
    }
    if off.x > 0.5 && has_prev {
        let n = v.list()[v.pos - 1];
        let it = app.item(n).clone();
        paint(app, ui, &it, area, center - vec2(w, 0.0), 1.0);
    }
    // While pulling up / down: where it goes.
    if off.y.abs() > 20.0 && v.axis == Some(false) {
        let d = if off.y < 0.0 { 1 } else { -1 };
        let txt = if v.can_group(d) {
            let next = if !v.sections.is_empty() {
                let cur = v.sections.iter().rposition(|(_, s)| *s <= v.pos).unwrap_or(0) as i64 + d as i64;
                v.sections[cur as usize].0.clone()
            } else {
                v.lists[(v.g as i64 + d as i64) as usize].title.clone()
            };
            format!("{} {}: {next}", if d > 0 { "Next" } else { "Previous" }, v.view.group_word())
        } else {
            format!("No {} {}", if d > 0 { "next" } else { "previous" }, v.view.group_word())
        };
        let at = if d > 0 { pos2(area.center().x, area.bottom() - 90.0) } else { pos2(area.center().x, area.top() + 90.0) };
        pill(ui, at, &txt);
    }
    // Preload the neighbours (photos only: videos are opened when shown).
    for d in [1i64, -1] {
        let p = v.pos as i64 + d;
        if p >= 0 && (p as usize) < v.list().len() {
            let it = app.item(v.list()[p as usize]).clone();
            app.loader.request(&it, Kind::Screen);
        }
    }

    // ---------------------------------------------------------------- video
    let settled = off.length() < 2.0;
    if item.video && settled && v.video_id != item.id {
        stop_video(v);
        v.video = Some(Video::new(&item.path, app.shots.is_some(), false));
        v.video_id = item.id;
    }
    if !item.video || v.video_id != item.id {
        if v.video.is_some() && settled {
            stop_video(v);
        }
    }
    if let (true, Some(vid)) = (item.video, v.video.clone()) {
        let st = vid.state();
        let size = if st.w > 0 && st.h > 0 {
            vec2(st.w as f32, st.h as f32)
        } else {
            shown.map(|r| r.size()).unwrap_or(vec2(16.0, 9.0))
        };
        let r = fit(size, area, zoom, center + v.pan);
        ui.painter().add(vid.paint(r));
        if st.playing || !st.has_frame {
            ctx.request_repaint();
        }
        v.screen_on = st.playing;
        if st.failed && !cfg!(target_os = "android") {
            pill(ui, area.center() + vec2(0.0, 60.0), "Videos play in the Android app");
        } else if st.failed {
            pill(ui, area.center() + vec2(0.0, 60.0), "This video can't be played");
        }
        video_controls(ui, v, &vid, st, area);
    }

    // ---------------------------------------------------------------- banner, chrome
    if let Some((t, until)) = v.banner.clone() {
        if now < until {
            pill(ui, pos2(area.center().x, area.top() + 70.0), &t);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        } else {
            v.banner = None;
        }
    }
    let mut keep = true;
    if v.chrome {
        keep = chrome(app, ui, v, &item, area);
    }
    keep
}

pub fn pill(ui: &egui::Ui, at: egui::Pos2, text: &str) {
    let p = ui.painter();
    let g = p.layout_no_wrap(text.to_string(), egui::FontId::proportional(16.0), Color32::WHITE);
    let r = Rect::from_center_size(at, g.size() + vec2(30.0, 16.0));
    p.rect_filled(r, egui::CornerRadius::same(20), Color32::from_black_alpha(190));
    p.galley(r.min + vec2(15.0, 8.0), g, Color32::WHITE);
}

fn video_controls(ui: &mut egui::Ui, v: &mut Viewer, vid: &Video, st: crate::video::State, area: Rect) {
    if st.failed {
        return;
    }
    let paused = st.prepared && !st.playing;
    // Big play button while paused or ended (the whole middle area plays / pauses when the buttons show).
    if paused || st.ended {
        let c = area.center();
        let r = Rect::from_center_size(c, vec2(96.0, 96.0));
        let p = ui.painter();
        p.circle_filled(c, 44.0, Color32::from_black_alpha(150));
        let tri = vec![c + vec2(-13.0, -20.0), c + vec2(-13.0, 20.0), c + vec2(22.0, 0.0)];
        p.add(egui::Shape::convex_polygon(tri, Color32::WHITE, egui::Stroke::NONE));
        if ui.interact(r, ui.scope_id().with("bigplay"), Sense::click()).clicked() {
            vid.play();
        }
    }
    if !v.chrome {
        return;
    }
    let [_, bottom, left, right] = crate::system_bars(ui.ctx());
    let bar = Rect::from_min_max(pos2(area.left() + left + 12.0, area.bottom() - bottom - 150.0), pos2(area.right() - right - 12.0, area.bottom() - bottom - 96.0));
    ui.painter().rect_filled(bar.expand(4.0), 14.0, Color32::from_black_alpha(150));
    ui.scope_builder(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        let icon = if st.playing { "⏸" } else { "▶" };
        if ui.add(egui::Button::new(RichText::new(icon).size(22.0)).frame(false).min_size(vec2(48.0, 44.0))).clicked() {
            if st.playing { vid.pause() } else { vid.play() }
        }
        let mute = if vid.muted() { "🔇" } else { "🔊" };
        let time = format!("{} / {}", media::duration(st.pos_ms), media::duration(st.dur_ms));
        let tw = 120.0;
        let sw = (ui.available_width() - tw - 60.0).max(60.0);
        let mut pos = st.pos_ms as f64;
        ui.spacing_mut().slider_width = sw;
        let s = ui.add(egui::Slider::new(&mut pos, 0.0..=st.dur_ms.max(1) as f64).show_value(false));
        if s.changed() {
            vid.seek(pos as u64);
        }
        ui.label(RichText::new(time).size(14.0));
        if ui.add(egui::Button::new(RichText::new(mute).size(20.0)).frame(false).min_size(vec2(44.0, 44.0))).clicked() {
            vid.mute(!vid.muted());
        }
    });
}

/// Name and date at the top, actions at the bottom. Returns false to close the viewer.
fn chrome(app: &mut App, ui: &mut egui::Ui, v: &mut Viewer, item: &Item, area: Rect) -> bool {
    let [top, bottom, left, right] = crate::system_bars(ui.ctx());
    let p = ui.painter();
    let top_r = Rect::from_min_max(area.min, pos2(area.right(), area.top() + top + 70.0));
    p.rect_filled(top_r, 0.0, Color32::from_black_alpha(150));
    let bot_r = Rect::from_min_max(pos2(area.left(), area.bottom() - bottom - 88.0), area.max);
    p.rect_filled(bot_r, 0.0, Color32::from_black_alpha(150));

    let mut keep = true;
    let mut inner = Rect::from_min_max(pos2(area.left() + left + 6.0, area.top() + top + 6.0), pos2(area.right() - right - 6.0, area.top() + top + 66.0));
    if !item.video {
        // ⋮ at the top right: Set as wallpaper.
        let m = Rect::from_min_max(pos2(inner.right() - 52.0, inner.top()), inner.max);
        inner.max.x -= 56.0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(m).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            crate::grid::menu_popup(ui, |ui| {
                if ui.add(egui::Button::new("Set as wallpaper…").min_size(vec2(220.0, 44.0))).clicked() {
                    plat::set_wallpaper(item);
                }
            });
        });
    }
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        if crate::icons::button(ui, crate::icons::Icon::Back).clicked() {
            keep = false;
        }
        ui.vertical(|ui| {
            ui.add(egui::Label::new(RichText::new(item.name()).size(16.0).strong()).truncate());
            let sub = format!("{}  ·  {} of {}  ·  {}", media::date_time(item.taken), v.pos + 1, v.list().len(), v.group_label());
            ui.add(egui::Label::new(RichText::new(sub).size(13.0).color(DIM)).truncate());
        });
    });
    if !keep {
        app.reveal = Some(item.id);
        app.go(v.leave_to());
        return false;
    }

    let row = Rect::from_min_max(pos2(area.left() + left, area.bottom() - bottom - 84.0), pos2(area.right() - right, area.bottom() - bottom - 4.0));
    use crate::icons::Icon;
    let mut acts: Vec<(Icon, &str, u8)> = Vec::new();
    if !item.video {
        acts.push((Icon::Rotate, "Rotate", 0));
        acts.push((Icon::Tools, "Tools", 7));
    }
    acts.extend([
        (Icon::Share, "Share", 1),
        (Icon::Rename, "Rename", 2),
        (Icon::Copy, "Copy", 3),
        (Icon::Move, "Move", 4),
        (Icon::Delete, "Delete", 5),
        (Icon::Info, "Info", 6),
    ]);
    let bw = (row.width() / acts.len() as f32).min(96.0);
    let x0 = row.center().x - bw * acts.len() as f32 / 2.0;
    if v.tools {
        tools_menu(ui, v, item, pos2((x0 + bw * 1.5).max(row.left() + 124.0), row.top() - 10.0));
    }
    for (k, (glyph, label, code)) in acts.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x0 + k as f32 * bw, row.top()), vec2(bw, row.height()));
        let resp = ui.interact(r, ui.scope_id().with(("act", *code)), Sense::click());
        let col = if *code == 5 { DANGER } else if resp.is_pointer_button_down_on() || (*code == 7 && v.tools) { ACCENT } else { Color32::WHITE };
        let p = ui.painter();
        crate::icons::paint(p, *glyph, r.center() - vec2(0.0, 12.0), 26.0, col);
        p.text(r.center() + vec2(0.0, 18.0), egui::Align2::CENTER_CENTER, *label, egui::FontId::proportional(12.5), col);
        if resp.clicked() {
            let ids = vec![item.id];
            match code {
                0 => ops::rotate(app, item.clone()),
                1 => plat::share(&[item]),
                2 => app.dialog = Some(ops::Dialog::rename(item)),
                3 => app.dialog = Some(ops::Dialog::dest(ids, false)),
                4 => app.dialog = Some(ops::Dialog::dest(ids, true)),
                5 => app.dialog = Some(ops::Dialog::delete(ids)),
                7 => v.tools = !v.tools,
                _ => app.dialog = Some(ops::Dialog::Info(item.id)),
            }
        }
    }
    true
}

/// The Tools menu, its bottom middle at `at`.
fn tools_menu(ui: &egui::Ui, v: &mut Viewer, item: &Item, at: egui::Pos2) {
    let ctx = ui.ctx().clone();
    egui::Area::new(egui::Id::new("tools_menu")).order(egui::Order::Foreground).fixed_pos(at).pivot(egui::Align2::CENTER_BOTTOM).show(&ctx, |ui| {
        egui::Frame::new().fill(crate::SURFACE).corner_radius(14.0).inner_margin(8.0).show(ui, |ui| {
            let mut entry = |name: &str| ui.add(egui::Button::new(RichText::new(name).size(16.0)).min_size(vec2(220.0, 48.0))).clicked();
            if entry("Crop") {
                v.reset_zoom();
                v.chrome = false;
                v.tools = false;
                v.crop = Some(Crop::new(item.id));
            }
            if entry("Adjust colours") {
                v.start_adjust(&ctx, item, Look::default());
            }
            if entry("Black & white") {
                v.start_adjust(&ctx, item, Look { bw: true, ..Default::default() });
            }
            if entry("Negative") {
                v.start_adjust(&ctx, item, Look { negative: true, ..Default::default() });
            }
        });
    });
}

// ==================================================================== crop

/// The crop screen: the whole picture with the box over it, ratios and Save at the bottom.
fn crop_screen(app: &mut App, ui: &mut egui::Ui, v: &mut Viewer, item: &Item, area: Rect) -> bool {
    let ctx = ui.ctx().clone();
    let [top, bottom, left, right] = crate::system_bars(&ctx);
    let top_r = Rect::from_min_max(area.min, pos2(area.right(), area.top() + top + 64.0));
    let bot_r = Rect::from_min_max(pos2(area.left(), area.bottom() - bottom - 124.0), area.max);
    let space = Rect::from_min_max(
        pos2(area.left() + left + 28.0, top_r.bottom() + 24.0),
        pos2(area.right() - right - 28.0, bot_r.top() - 24.0),
    );
    let Some((tex, tsize)) = best(app, item, 1.0) else {
        ui.put(Rect::from_center_size(space.center(), vec2(40.0, 40.0)), egui::Spinner::new().size(32.0));
        return true;
    };
    let (pw, ph) = item.shown_size();
    let psize = if pw > 0 && ph > 0 { vec2(pw as f32, ph as f32) } else { tsize };
    let ir = fit(psize, space, 1.0, space.center());
    egui::Image::new((tex, ir.size())).paint_at(ui, ir);

    let c = v.crop.as_mut().unwrap();
    let aspect = c.aspect(psize.x, psize.y);
    let to_screen = |n: Rect| Rect::from_min_max(ir.lerp_inside(n.min.to_vec2()), ir.lerp_inside(n.max.to_vec2()));
    let to_parts = |s: Rect| {
        let a = (s.min - ir.min) / ir.size();
        let b = (s.max - ir.min) / ir.size();
        Rect::from_min_max(pos2(a.x.clamp(0.0, 1.0), a.y.clamp(0.0, 1.0)), pos2(b.x.clamp(0.0, 1.0), b.y.clamp(0.0, 1.0)))
    };
    let min = 48.0f32.min(ir.width() * 0.4).min(ir.height() * 0.4);

    // ---------------------------------------------------------------- dragging the box
    let resp = ui.interact(space.expand(24.0), ui.scope_id().with("crop"), Sense::drag());
    let mut sr = to_screen(c.r);
    if resp.drag_started() && !c.asking {
        c.grab = resp.interact_pointer_pos().and_then(|p| {
            let corners = [sr.left_top(), sr.right_top(), sr.right_bottom(), sr.left_bottom()];
            let (k, d) = corners.iter().enumerate().map(|(k, q)| (k, q.distance(p))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            if d < 44.0 {
                return Some(Grab::Corner(k as u8));
            }
            if aspect.is_none() {
                let in_x = p.x > sr.left() && p.x < sr.right();
                let in_y = p.y > sr.top() && p.y < sr.bottom();
                let edges = [
                    (in_y, (p.x - sr.left()).abs()),
                    (in_x, (p.y - sr.top()).abs()),
                    (in_y, (p.x - sr.right()).abs()),
                    (in_x, (p.y - sr.bottom()).abs()),
                ];
                if let Some((k, _)) = edges.iter().enumerate().filter(|(_, (ok, d))| *ok && *d < 30.0).min_by(|a, b| a.1.1.total_cmp(&b.1.1)) {
                    return Some(Grab::Edge(k as u8));
                }
            }
            if sr.contains(p) { Some(Grab::Move) } else { None }
        });
    }
    if resp.dragged() && !c.asking {
        if let (Some(g), Some(p)) = (c.grab, resp.interact_pointer_pos()) {
            sr = drag_box(sr, ir, g, p, resp.drag_delta(), aspect, min);
            c.r = to_parts(sr);
        }
    }
    if resp.drag_stopped() {
        c.grab = None;
    }

    // ---------------------------------------------------------------- drawing the box
    let p = ui.painter();
    let shade = Color32::from_black_alpha(165);
    p.rect_filled(Rect::from_min_max(ir.min, pos2(ir.right(), sr.top())), 0.0, shade);
    p.rect_filled(Rect::from_min_max(pos2(ir.left(), sr.bottom()), ir.max), 0.0, shade);
    p.rect_filled(Rect::from_min_max(pos2(ir.left(), sr.top()), pos2(sr.left(), sr.bottom())), 0.0, shade);
    p.rect_filled(Rect::from_min_max(pos2(sr.right(), sr.top()), pos2(ir.right(), sr.bottom())), 0.0, shade);
    let thin = egui::Stroke::new(1.0, Color32::from_white_alpha(90));
    for k in 1..3 {
        let f = k as f32 / 3.0;
        let x = sr.left() + sr.width() * f;
        let y = sr.top() + sr.height() * f;
        p.line_segment([pos2(x, sr.top()), pos2(x, sr.bottom())], thin);
        p.line_segment([pos2(sr.left(), y), pos2(sr.right(), y)], thin);
    }
    p.rect_stroke(sr, 0.0, egui::Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Middle);
    let thick = egui::Stroke::new(5.0, Color32::WHITE);
    let arm = 22.0f32.min(sr.width() / 3.0).min(sr.height() / 3.0);
    for (q, dx, dy) in [(sr.left_top(), 1.0, 1.0), (sr.right_top(), -1.0, 1.0), (sr.right_bottom(), -1.0, -1.0), (sr.left_bottom(), 1.0, -1.0)] {
        p.line_segment([q, q + vec2(arm * dx, 0.0)], thick);
        p.line_segment([q, q + vec2(0.0, arm * dy)], thick);
    }
    if aspect.is_none() {
        for (a, b) in [
            (pos2(sr.center().x - arm, sr.top()), pos2(sr.center().x + arm, sr.top())),
            (pos2(sr.center().x - arm, sr.bottom()), pos2(sr.center().x + arm, sr.bottom())),
            (pos2(sr.left(), sr.center().y - arm), pos2(sr.left(), sr.center().y + arm)),
            (pos2(sr.right(), sr.center().y - arm), pos2(sr.right(), sr.center().y + arm)),
        ] {
            p.line_segment([a, b], thick);
        }
    }

    // ---------------------------------------------------------------- bars
    p.rect_filled(top_r, 0.0, Color32::from_black_alpha(170));
    p.rect_filled(bot_r, 0.0, Color32::from_black_alpha(170));
    let out_w = (c.r.width() * psize.x).round() as u32;
    let out_h = (c.r.height() * psize.y).round() as u32;
    let mut cancel = false;
    let inner = Rect::from_min_max(pos2(area.left() + left + 6.0, area.top() + top + 4.0), pos2(area.right() - right - 12.0, top_r.bottom() - 4.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        if crate::icons::button(ui, crate::icons::Icon::Close).clicked() {
            cancel = true;
        }
        ui.label(RichText::new("Crop").size(18.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{out_w} × {out_h}")).size(14.0).color(DIM));
        });
    });
    let rows = Rect::from_min_max(pos2(area.left() + left + 12.0, bot_r.top() + 8.0), pos2(area.right() - right - 12.0, area.bottom() - bottom - 6.0));
    let mut set_ratio = None;
    let mut reset = false;
    let mut save = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(rows).layout(egui::Layout::top_down(egui::Align::Center)), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (k, name) in RATIOS.iter().enumerate() {
                let on = c.ratio == k;
                let b = egui::Button::new(RichText::new(*name).size(14.0)).fill(if on { ACCENT.linear_multiply(0.55) } else { RAISED }).min_size(vec2(62.0, 40.0));
                if ui.add(b).clicked() {
                    set_ratio = Some(k);
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new("Reset").min_size(vec2(110.0, 46.0))).clicked() {
                reset = true;
            }
            let b = egui::Button::new(RichText::new("Save…").strong().color(Color32::WHITE)).fill(ACCENT).min_size(vec2(150.0, 46.0));
            if ui.add(b).clicked() {
                save = true;
            }
        });
    });
    if let Some(k) = set_ratio {
        c.ratio = k;
        if let Some(a) = c.aspect(psize.x, psize.y) {
            // The biggest box of that shape, in the middle.
            let (w, h) = if ir.width() / ir.height() > a { (ir.height() * a, ir.height()) } else { (ir.width(), ir.width() / a) };
            c.r = to_parts(Rect::from_center_size(ir.center(), vec2(w, h)));
        }
    }
    if reset {
        *c = Crop::new(c.id);
    }
    if save {
        c.asking = true;
    }
    if cancel {
        v.crop = None;
        return true;
    }

    // ---------------------------------------------------------------- save: new copy or replace
    if c.asking {
        let whole = c.r.width() > 0.999 && c.r.height() > 0.999;
        let size = format!("{out_w} × {out_h} pixels");
        let warn = whole.then_some("The box still covers the whole picture: drag its corners in first.");
        match save_question(&ctx, item, SaveAsk { title: "Save the cropped picture", sub: &size, warn, word: "cropped" }) {
            Some(Some(replace)) => {
                let r = c.parts();
                v.crop = None;
                ops::crop(app, item.clone(), r, replace);
            }
            Some(None) => c.asking = false,
            None => {}
        }
    }
    true
}

/// What the save question says.
pub struct SaveAsk<'a> {
    pub title: &'a str,
    pub sub: &'a str,
    /// Why it can't be saved yet (the save buttons are off).
    pub warn: Option<&'a str>,
    /// "cropped" / "adjusted": in the text and the new file's name.
    pub word: &'a str,
}

/// Asks: save as a new copy, or replace the original. None while it is open, Some(None) when
/// cancelled, Some(Some(replace)) when chosen.
pub fn save_question(ctx: &egui::Context, item: &Item, ask: SaveAsk) -> Option<Option<bool>> {
    let mut choice: Option<bool> = None;
    let mut close = false;
    let ok = ask.warn.is_none();
    let w = 400.0f32.min(ctx.content_rect().width() - 40.0);
    let m = egui::Modal::new(egui::Id::new("save_question")).show(ctx, |ui| {
        ui.set_width(w);
        ui.label(RichText::new(ask.title).size(20.0).strong());
        ui.add(egui::Label::new(RichText::new(ask.sub).color(DIM)).truncate());
        if let Some(t) = ask.warn {
            ui.label(RichText::new(t).color(DANGER));
        }
        ui.add_space(8.0);
        let new_name = ops::copy_path(item, ask.word);
        let b = egui::Button::new(RichText::new("Save as a new copy").color(Color32::WHITE)).fill(ACCENT).min_size(vec2(w - 16.0, 48.0));
        if ui.add_enabled(ok, b).clicked() {
            choice = Some(false);
        }
        ui.label(RichText::new(format!("The original stays as it is. New file: {}", media::folder_name(&new_name))).color(DIM).size(13.5));
        ui.add_space(8.0);
        if ops::can_replace(item) {
            let b = egui::Button::new(RichText::new("Replace the original").color(Color32::WHITE)).fill(DANGER).min_size(vec2(w - 16.0, 48.0));
            if ui.add_enabled(ok, b).clicked() {
                choice = Some(true);
            }
            ui.label(RichText::new(format!("The original is overwritten with the {} picture: there is no undo.", ask.word)).color(DIM).size(13.5));
        } else {
            ui.label(RichText::new("This kind of picture can only be saved as a new JPEG copy.").color(DIM).size(13.5));
        }
        ui.add_space(8.0);
        if ui.add(egui::Button::new("Cancel").min_size(vec2(120.0, 44.0))).clicked() {
            close = true;
        }
    });
    if choice.is_some() {
        Some(choice)
    } else if close || m.should_close() {
        Some(None)
    } else {
        None
    }
}

/// Moves a corner, an edge or the whole box (screen points) to the finger at `p`, inside `ir`.
fn drag_box(sr: Rect, ir: Rect, g: Grab, p: egui::Pos2, delta: Vec2, aspect: Option<f32>, min: f32) -> Rect {
    let p = p.clamp(ir.min, ir.max);
    match g {
        Grab::Move => {
            let mut d = delta;
            d.x = d.x.clamp(ir.left() - sr.left(), ir.right() - sr.right());
            d.y = d.y.clamp(ir.top() - sr.top(), ir.bottom() - sr.bottom());
            sr.translate(d)
        }
        Grab::Corner(k) => {
            // The opposite corner stays put.
            let (ax, ay, sx, sy) = match k {
                0 => (sr.right(), sr.bottom(), -1.0, -1.0),
                1 => (sr.left(), sr.bottom(), 1.0, -1.0),
                2 => (sr.left(), sr.top(), 1.0, 1.0),
                _ => (sr.right(), sr.top(), -1.0, 1.0),
            };
            let room_x = if sx > 0.0 { ir.right() - ax } else { ax - ir.left() };
            let room_y = if sy > 0.0 { ir.bottom() - ay } else { ay - ir.top() };
            let dx = ((p.x - ax) * sx).max(0.0);
            let dy = ((p.y - ay) * sy).max(0.0);
            let (w, h) = match aspect {
                Some(a) => {
                    let w = dx.max(dy * a).max(min.max(min * a)).min(room_x).min(room_y * a);
                    (w, w / a)
                }
                None => (dx.clamp(min.min(room_x), room_x.max(min.min(room_x))), dy.clamp(min.min(room_y), room_y.max(min.min(room_y)))),
            };
            Rect::from_two_pos(pos2(ax, ay), pos2(ax + w * sx, ay + h * sy))
        }
        Grab::Edge(k) => {
            let mut r = sr;
            match k {
                0 => r.min.x = p.x.min(r.max.x - min),
                1 => r.min.y = p.y.min(r.max.y - min),
                2 => r.max.x = p.x.max(r.min.x + min),
                _ => r.max.y = p.y.max(r.min.y + min),
            }
            r.intersect(ir)
        }
    }
}
