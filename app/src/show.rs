//! Slideshow and photo frame: full screen, no frames or borders, the screen kept on, soft fades.
//! Tap for pause / next / exit; Back leaves.

use crate::loader::Kind;
use crate::media::{self, Group, View};
use crate::settings::{Fit, Order, SECONDS, TIMERS, hhmm, seconds_label, timer_label};
use crate::video::Video;
use crate::{ACCENT, App, BG, DIM, RAISED, SURFACE, Screen, plat};
use egui::{Color32, Rect, RichText, Sense, vec2};

pub struct Setup {
    pub folders: std::collections::BTreeSet<String>,
}

pub struct Show {
    order: Vec<u32>,
    pos: usize,
    shown_at: f64,
    /// Previous picture and when the fade to the current one began.
    fade: Option<(u32, f64)>,
    paused: bool,
    overlay_until: f64,
    video: Option<(u32, Video)>,
    /// From "Slideshow of these" (a one-off list), not the photo frame folders.
    list_mode: bool,
    seed: u64,
    /// Sleep timer: when (ctx time) the photo frame stops.
    pub(crate) stop_at: Option<f64>,
    /// Local minute of the day last frame (for "turn off at").
    last_min: i32,
}

fn local_minute() -> i32 {
    (plat::local_now_ms().rem_euclid(86_400_000) / 60_000) as i32
}

/// Did the clock pass minute `t` going from `a` to `b` (around midnight too)?
fn crossed(a: i32, b: i32, t: i32) -> bool {
    let d = (b - a).rem_euclid(1440);
    let dt = (t - a).rem_euclid(1440);
    d > 0 && dt > 0 && dt <= d
}

const FADE: f64 = 1.2;

/// Opens the photo frame setup, with these folders ticked (else the saved ones).
pub fn open_setup(app: &mut App, folders: Option<Vec<String>>) {
    let f = folders.unwrap_or_else(|| app.s.slideshow.folders.clone());
    app.setup = Some(Setup { folders: f.into_iter().collect() });
    app.go(Screen::ShowSetup);
}

fn rand(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

/// Starts a slideshow: of `list` (indices into the library) or, without one, the photo frame folders.
pub fn start(app: &mut App, ctx: &egui::Context, list: Option<Vec<u32>>) {
    let list_mode = list.is_some();
    let ss = app.s.slideshow.clone();
    let mut order: Vec<u32> = match list {
        Some(l) => l,
        None => app
            .lib
            .iter()
            .enumerate()
            .filter(|(_, i)| ss.videos || !i.video)
            .filter(|(_, i)| ss.folders.is_empty() || ss.folders.iter().any(|f| f == i.folder()))
            .map(|(n, _)| n as u32)
            .collect(),
    };
    if !ss.videos {
        order.retain(|&n| !app.lib[n as usize].video);
    }
    if order.is_empty() {
        app.toast(ctx, "No photos to show in those folders.");
        return;
    }
    let mut seed = (ctx.input(|i| i.time) * 1e6) as u64 ^ 0x9E37_79B9_7F4A_7C15 ^ std::process::id() as u64;
    match ss.order {
        Order::Shuffle => shuffle(&mut order, &mut seed),
        Order::NewestFirst => {}
        Order::OldestFirst => order.reverse(),
    }
    let now = ctx.input(|i| i.time);
    let stop_at = (!list_mode && ss.timer_min > 0).then(|| now + ss.timer_min as f64 * 60.0);
    app.show = Some(Show {
        order,
        pos: 0,
        shown_at: now,
        fade: None,
        paused: false,
        overlay_until: 0.0,
        video: None,
        list_mode,
        seed,
        stop_at,
        last_min: local_minute(),
    });
    plat::full_screen(true);
    app.go(Screen::Show);
}

fn shuffle(v: &mut [u32], seed: &mut u64) {
    for i in (1..v.len()).rev() {
        let j = (rand(seed) % (i as u64 + 1)) as usize;
        v.swap(i, j);
    }
}

/// Leaving the slideshow screen: the bars come back (screen-on follows the Keep awake setting).
pub fn leave() {
    plat::full_screen(false);
}

pub fn screen(app: &mut App, ui: &mut egui::Ui) {
    let Some(mut sh) = app.show.take() else {
        app.go(Screen::Home);
        return;
    };
    let keep = egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ui, |ui| body(app, ui, &mut sh)).inner;
    if keep && app.screen == Screen::Show {
        app.show = Some(sh);
    } else if app.screen == Screen::Show {
        let to = if sh.list_mode || app.setup.is_none() { Screen::Home } else { Screen::ShowSetup };
        app.go(to);
    }
}

fn draw(app: &mut App, ui: &egui::Ui, n: u32, area: Rect, alpha: f32) -> bool {
    let item = app.lib[n as usize].clone();
    let Some(t) = app.loader.get(&item, Kind::Screen) else { return false };
    let size = t.size_vec2();
    let id = t.id();
    let fill = app.s.slideshow.fit == Fit::Fill;
    let k = if fill { (area.width() / size.x).max(area.height() / size.y) } else { (area.width() / size.x).min(area.height() / size.y) };
    let r = Rect::from_center_size(area.center(), size * k);
    let tint = Color32::from_white_alpha((alpha * 255.0) as u8);
    // Fill: the picture is larger than the screen; the panel clips it (no bars, no borders).
    egui::Image::new((id, r.size())).tint(tint).paint_at(ui, r);
    true
}

fn body(app: &mut App, ui: &mut egui::Ui, sh: &mut Show) -> bool {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let area = ui.max_rect();
    let secs = app.s.slideshow.seconds as f64;
    let len = sh.order.len();
    let cur = sh.order[sh.pos % len];
    let next = sh.order[(sh.pos + 1) % len];
    let cur_item = app.lib[cur as usize].clone();
    let next_item = app.lib[next as usize].clone();

    // Sleep timer and "turn off at" (photo frame only): stop, close, screen off.
    let local = plat::local_now_ms();
    let min_now = (local.rem_euclid(86_400_000) / 60_000) as i32;
    if !sh.list_mode {
        let off = app.s.slideshow.off_at;
        let timer_done = sh.stop_at.is_some_and(|t| now >= t);
        let at_time = off >= 0 && crossed(sh.last_min, min_now, off);
        sh.last_min = min_now;
        if timer_done || at_time {
            crate::power_off(app);
            return false;
        }
    }
    if !sh.list_mode || app.s.slideshow.clock {
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
    // The next one, ready before it's needed.
    app.loader.request(&next_item, Kind::Screen);

    let mut advance = false;
    let cur_ready;
    if cur_item.video {
        // Videos (if chosen): muted, to the end (at most 60 s), then on.
        if sh.video.as_ref().map(|v| v.0) != Some(cur) {
            sh.video = Some((cur, Video::new(&cur_item.path, true, false)));
        }
        let (_, vid) = sh.video.as_ref().unwrap();
        let st = vid.state();
        let poster = draw(app, ui, cur, area, 1.0);
        let size = if st.w > 0 { vec2(st.w as f32, st.h as f32) } else { vec2(16.0, 9.0) };
        let fill = app.s.slideshow.fit == Fit::Fill;
        let k = if fill { (area.width() / size.x).max(area.height() / size.y) } else { (area.width() / size.x).min(area.height() / size.y) };
        ui.painter().add(vid.paint(Rect::from_center_size(area.center(), size * k)));
        ctx.request_repaint();
        cur_ready = poster || st.has_frame;
        if st.ended || st.failed || now - sh.shown_at > 60.0 {
            advance = !sh.paused;
        }
    } else {
        sh.video = None;
        if let Some((prev, t0)) = sh.fade {
            let a = ((now - t0) / FADE).clamp(0.0, 1.0) as f32;
            draw(app, ui, prev, area, 1.0);
            cur_ready = draw(app, ui, cur, area, a);
            if a >= 1.0 || !cur_ready {
                if a >= 1.0 {
                    sh.fade = None;
                }
            }
            ctx.request_repaint();
        } else {
            cur_ready = draw(app, ui, cur, area, 1.0);
        }
        if app.loader.failed(cur_item.id, Kind::Screen) {
            advance = true;
        }
        if !sh.paused && now - sh.shown_at >= secs {
            advance = true;
        }
    }
    if !cur_ready {
        // Not decoded yet: wait (the timer starts when it shows).
        sh.shown_at = now;
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    // Move on once the next one is ready (or failed: then it's skipped next time).
    let next_ready = next_item.video || app.loader.get(&next_item, Kind::Screen).is_some() || app.loader.failed(next_item.id, Kind::Screen);
    if advance && next_ready {
        sh.fade = if cur_item.video { None } else { Some((cur, now)) };
        sh.pos += 1;
        if sh.pos >= len {
            sh.pos = 0;
            if app.s.slideshow.order == Order::Shuffle && len > 2 {
                let last = sh.order[len - 1];
                shuffle(&mut sh.order, &mut sh.seed);
                if sh.order[0] == last {
                    sh.order.swap(0, len - 1);
                }
            }
        }
        sh.shown_at = now;
        ctx.request_repaint();
    } else if !sh.paused {
        let left = (secs - (now - sh.shown_at)).max(0.05);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.min(0.5)));
    }

    // Clock (optional): bottom right, soft shadow, no box.
    if app.s.slideshow.clock {
        let big = (area.width().min(area.height()) * 0.075).clamp(34.0, 96.0);
        let days = local.div_euclid(86_400_000);
        let (_, m, d) = media::civil(local);
        let wd = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][(days + 4).rem_euclid(7) as usize];
        let date = format!("{wd} {d} {}", media::MONTHS[m as usize - 1]);
        let p = ui.painter();
        let at = area.right_bottom() - vec2(big * 0.6, big * 0.5);
        let small = egui::FontId::proportional(big * 0.32);
        for (off, col) in [(vec2(2.0, 2.0), Color32::from_black_alpha(150)), (vec2(0.0, 0.0), Color32::from_white_alpha(235))] {
            p.text(at + off, egui::Align2::RIGHT_BOTTOM, &date, small.clone(), col);
            p.text(at + off - vec2(0.0, big * 0.42), egui::Align2::RIGHT_BOTTOM, hhmm(min_now), egui::FontId::proportional(big), col);
        }
    }

    // Tap: controls for a few seconds.
    let resp = ui.interact(area, ui.scope_id().with("show"), Sense::click());
    if resp.clicked() {
        sh.overlay_until = if now < sh.overlay_until { 0.0 } else { now + 5.0 };
    }
    let mut keep = true;
    if now < sh.overlay_until {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        let bar = Rect::from_center_size(egui::pos2(area.center().x, area.bottom() - 90.0), vec2(330.0f32.min(area.width() - 20.0), 70.0));
        ui.painter().rect_filled(bar, 35.0, Color32::from_black_alpha(170));
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink(8.0)).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            let b = |t: &str| egui::Button::new(RichText::new(t).size(18.0)).frame(false).min_size(vec2(100.0, 52.0));
            if ui.add(b(if sh.paused { "▶ Play" } else { "⏸ Pause" })).clicked() {
                sh.paused = !sh.paused;
                sh.shown_at = now;
                sh.overlay_until = now + 5.0;
            }
            if ui.add(b("⏭ Next")).clicked() {
                sh.shown_at = now - secs - 1.0;
                sh.overlay_until = now + 5.0;
                if cur_item.video {
                    sh.video = None;
                    sh.pos += 1;
                    if sh.pos >= len {
                        sh.pos = 0;
                    }
                }
            }
            if ui.add(b("✕ Exit")).clicked() {
                keep = false;
            }
        });
        let mut name = format!("{}  ·  {}", cur_item.name(), media::date_time(cur_item.taken));
        if let Some(t) = sh.stop_at {
            name.push_str(&format!("  ·  turns off in {} min", ((t - now) / 60.0).ceil().max(1.0) as i64));
        } else if !sh.list_mode && app.s.slideshow.off_at >= 0 {
            name.push_str(&format!("  ·  turns off at {}", hhmm(app.s.slideshow.off_at)));
        }
        let p = ui.painter();
        let g = p.layout_no_wrap(name, egui::FontId::proportional(14.0), Color32::WHITE);
        let r = Rect::from_center_size(egui::pos2(area.center().x, bar.top() - 26.0), g.size() + vec2(20.0, 10.0));
        p.rect_filled(r, 14.0, Color32::from_black_alpha(150));
        p.galley(r.min + vec2(10.0, 5.0), g, Color32::WHITE);
    }
    if !keep {
        app.show = None;
        let to = if sh.list_mode || app.setup.is_none() { Screen::Home } else { Screen::ShowSetup };
        app.go(to);
    }
    keep
}

pub fn setup_screen(app: &mut App, ui: &mut egui::Ui) {
    if app.setup.is_none() {
        open_setup(app, None);
    }
    egui::Panel::top("setup_top").frame(egui::Frame::new().fill(SURFACE).inner_margin(egui::Margin::symmetric(8, 6))).show_separator_line(false).show(ui, |ui| {
        ui.horizontal(|ui| {
            if crate::grid::icon_button(ui, crate::icons::Icon::Back).clicked() {
                app.back();
            }
            ui.label(RichText::new("Photo frame").size(20.0).strong());
        });
    });
    let folder_groups: Vec<Group> = media::groups(&app.lib, View::Folders, crate::media::Filter::Both);
    egui::Panel::bottom("setup_go").frame(egui::Frame::new().fill(SURFACE).inner_margin(12.0)).show_separator_line(false).show(ui, |ui| {
        let n = app.setup.as_ref().map(|s| s.folders.len()).unwrap_or(0);
        let what = if n == 0 { "all folders".to_string() } else { format!("{n} folder{}", if n == 1 { "" } else { "s" }) };
        ui.vertical_centered(|ui| {
            let b = egui::Button::new(RichText::new(format!("▶  Start ({what})")).size(19.0).color(Color32::WHITE))
                .fill(ACCENT.linear_multiply(0.6))
                .min_size(vec2(ui.available_width().min(420.0), 54.0));
            if ui.add(b).clicked() {
                if let Some(s) = &app.setup {
                    app.s.slideshow.folders = s.folders.iter().cloned().collect();
                }
                app.s.save();
                let ctx = ui.ctx().clone();
                start(app, &ctx, None);
            }
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(14, 10))).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(700.0);
            let ss = &mut app.s.slideshow;
            let mut changed = false;
            ui.label(RichText::new("Each photo shows for").strong());
            ui.horizontal_wrapped(|ui| {
                for &s in SECONDS {
                    if ui.add(egui::Button::selectable(ss.seconds == s, seconds_label(s)).min_size(vec2(64.0, 42.0))).clicked() {
                        ss.seconds = s;
                        changed = true;
                    }
                }
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Order").strong());
            ui.horizontal_wrapped(|ui| {
                for (o, name) in [(Order::Shuffle, "Shuffle"), (Order::NewestFirst, "Newest first"), (Order::OldestFirst, "Oldest first")] {
                    if ui.add(egui::Button::selectable(ss.order == o, name).min_size(vec2(0.0, 42.0))).clicked() {
                        ss.order = o;
                        changed = true;
                    }
                }
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Picture").strong());
            ui.horizontal_wrapped(|ui| {
                for (f, name) in [(Fit::Fill, "Fill the screen"), (Fit::Whole, "Whole photo")] {
                    if ui.add(egui::Button::selectable(ss.fit == f, name).min_size(vec2(0.0, 42.0))).clicked() {
                        ss.fit = f;
                        changed = true;
                    }
                }
            });
            ui.label(
                RichText::new(if ss.fit == Fit::Fill {
                    "Edge to edge, no bars or borders; the edges of some photos are cut off."
                } else {
                    "The whole photo; black at the sides when its shape differs from the screen."
                })
                .color(DIM)
                .size(14.0),
            );
            ui.add_space(8.0);
            changed |= ui.checkbox(&mut ss.videos, "Include videos (played without sound)").changed();
            changed |= ui.checkbox(&mut ss.autostart, "Start the photo frame when Snapshots opens").changed();
            changed |= ui.checkbox(&mut ss.clock, "Show a clock").changed();
            ui.add_space(8.0);
            ui.label(RichText::new("Turn off after").strong());
            ui.horizontal_wrapped(|ui| {
                for &m in TIMERS {
                    if ui.add(egui::Button::selectable(ss.timer_min == m, timer_label(m)).min_size(vec2(64.0, 42.0))).clicked() {
                        ss.timer_min = m;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Turn off at").strong());
            ui.horizontal_wrapped(|ui| {
                if ui.add(egui::Button::selectable(ss.off_at < 0, "Off").min_size(vec2(64.0, 42.0))).clicked() {
                    ss.off_at = -1;
                    changed = true;
                }
                let label = if ss.off_at >= 0 { hhmm(ss.off_at) } else { "Choose a time".into() };
                if ui.add(egui::Button::selectable(ss.off_at >= 0, label).min_size(vec2(80.0, 42.0))).clicked() && ss.off_at < 0 {
                    ss.off_at = 22 * 60;
                    changed = true;
                }
                if ss.off_at >= 0 {
                    if ui.add(egui::Button::new(RichText::new("−").size(20.0)).min_size(vec2(48.0, 42.0))).clicked() {
                        ss.off_at = (ss.off_at - 30).rem_euclid(1440);
                        changed = true;
                    }
                    if ui.add(egui::Button::new(RichText::new("+").size(20.0)).min_size(vec2(48.0, 42.0))).clicked() {
                        ss.off_at = (ss.off_at + 30).rem_euclid(1440);
                        changed = true;
                    }
                }
            });
            if ss.timer_min > 0 || ss.off_at >= 0 {
                if plat::can_lock() {
                    ui.label(RichText::new("Then Snapshots closes and the screen turns off, as with the power button.").color(DIM).size(14.0));
                } else {
                    ui.label(
                        RichText::new(
                            "Then Snapshots closes and the screen sleeps after the tablet's own screen timeout. \
                             To turn the screen off straight away, allow Snapshots to lock the screen (once):",
                        )
                        .color(DIM)
                        .size(14.0),
                    );
                    if ui.add(egui::Button::new("Allow turning the screen off…").min_size(vec2(0.0, 42.0))).clicked() {
                        plat::ask_lock();
                    }
                }
            }
            let awake = match app.s.awake {
                crate::settings::Awake::Never => "Note: Keep the screen awake is set to Never in Settings, so the screen will go to sleep as usual.",
                _ => "Handy for a tablet left on its charger: the screen stays on while it runs (see Keep the screen awake in Settings).",
            };
            ui.label(RichText::new(awake).color(DIM).size(14.0));
            if changed {
                app.s.save();
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Folders").strong());
                if ui.button("All").clicked() {
                    if let Some(s) = &mut app.setup {
                        s.folders.clear();
                    }
                }
            });
            ui.label(RichText::new("Tick the folders to show. None ticked: everything.").color(DIM).size(14.0));
            for g in &folder_groups {
                let photos = g.items.iter().filter(|&&n| !app.lib[n as usize].video).count();
                if photos == 0 && !app.s.slideshow.videos {
                    continue;
                }
                let on = app.setup.as_ref().is_some_and(|s| s.folders.contains(&g.key));
                let (resp, rect) = {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::click());
                    (resp, rect)
                };
                if ui.is_rect_visible(rect) {
                    let p = ui.painter();
                    p.rect_filled(rect, 12.0, if on { ACCENT.linear_multiply(0.25) } else { RAISED });
                    let thumb = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(52.0, 52.0));
                    let first = app.lib[g.items[0] as usize].clone();
                    if let Some(t) = app.loader.get(&first, Kind::Thumb) {
                        egui::Image::new((t.id(), thumb.size())).uv(crate::grid::square_uv(t.size_vec2())).corner_radius(8.0).paint_at(ui, thumb);
                    }
                    let p = ui.painter();
                    p.text(rect.min + vec2(70.0, 20.0), egui::Align2::LEFT_CENTER, &g.title, egui::FontId::proportional(16.0), Color32::WHITE);
                    p.text(rect.min + vec2(70.0, 44.0), egui::Align2::LEFT_CENTER, format!("{photos} photo{} · {}", if photos == 1 { "" } else { "s" }, g.sub), egui::FontId::proportional(13.0), DIM);
                    let c = rect.right_center() - vec2(26.0, 0.0);
                    p.circle_stroke(c, 12.0, egui::Stroke::new(2.0, if on { ACCENT } else { DIM }));
                    if on {
                        p.circle_filled(c, 8.0, ACCENT);
                    }
                }
                if resp.clicked() {
                    if let Some(s) = &mut app.setup {
                        if !s.folders.remove(&g.key) {
                            s.folders.insert(g.key.clone());
                        }
                    }
                }
            }
        });
    });
}
