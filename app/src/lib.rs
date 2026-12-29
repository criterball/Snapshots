//! Snapshots: a quick photo and video viewer for Android phones and tablets (Rust + egui).
//!
//! Years / Folders / Timeline views, Photos / Videos / Both filter, a swipe viewer (left-right:
//! next photo, up-down: next folder or year), a photo frame slideshow, and the basics: rotate,
//! rename, copy, move, share and permanent delete. No internet permission: nothing leaves the device.
//!
//! Android: NativeActivity (`app.snapshots.Main`) + `Bridge.java` (MediaStore, thumbnails, files,
//! MediaPlayer). The desktop build shows a folder (`--root`), for development and screenshots.

#![allow(deprecated)]

pub mod adjust;
pub mod drive;
pub mod grid;
pub mod icons;
pub mod loader;
pub mod media;
pub mod ops;
pub mod plat;
pub mod selftest;
pub mod settings;
pub mod show;
pub mod video;
pub mod viewer;

use egui::{Color32, RichText, vec2};
use media::{Filter, Group, Item, View};
use settings::Settings;
use std::collections::BTreeSet;
use std::sync::mpsc::Receiver;
use std::time::Instant;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const BG: Color32 = Color32::from_rgb(10, 10, 12);
pub const SURFACE: Color32 = Color32::from_rgb(24, 24, 28);
pub const RAISED: Color32 = Color32::from_rgb(38, 38, 44);
pub const ACCENT: Color32 = Color32::from_rgb(120, 170, 255);
pub const TEXT: Color32 = Color32::from_rgb(235, 235, 240);
pub const DIM: Color32 = Color32::from_rgb(150, 150, 160);
pub const DANGER: Color32 = Color32::from_rgb(235, 90, 80);

#[derive(Clone, Debug, PartialEq)]
pub enum Screen {
    /// Years, Folders or Timeline (`Settings::view`).
    Home,
    /// One year or folder, by its key.
    Group(String),
    Viewer,
    /// Photo frame: choosing folders and timing.
    ShowSetup,
    Show,
    Settings,
}

pub struct App {
    pub s: Settings,
    pub lib: Vec<Item>,
    /// Bumped whenever `lib` changes.
    pub lib_ver: u64,
    /// Groups of the current view + filter, rebuilt when either or the library changes.
    pub groups: Vec<Group>,
    groups_for: (View, Filter, u64),
    scan_rx: Option<Receiver<Result<Vec<Item>, String>>>,
    pub scan_started: Option<Instant>,
    pub scan_ms: Option<u128>,
    pub scan_error: Option<String>,
    pub access: bool,
    resumes: i32,
    pub loader: loader::Loader,
    pub screen: Screen,
    /// Selected items (grid) and folders (Folders view, for the photo frame).
    pub sel: BTreeSet<i64>,
    pub sel_folders: BTreeSet<String>,
    pub viewer: Option<viewer::Viewer>,
    pub show: Option<show::Show>,
    pub setup: Option<show::Setup>,
    pub dialog: Option<ops::Dialog>,
    pub job: Option<ops::Job>,
    pub toast: Option<(String, f64)>,
    /// Grid: keep this item in view when coming back from the viewer.
    pub reveal: Option<i64>,
    pub shots: Option<drive::Shots>,
    last_frame: Instant,
    /// Screen kept on right now (Keep awake setting).
    awake_on: bool,
    pub started: Instant,
    autostarted: bool,
    back_taps: BackTaps,
}

/// Back tapped three times quickly closes Snapshots (at most this many seconds between taps).
const BACK_GAP: f64 = 1.5;

#[derive(Default)]
pub struct BackTaps {
    n: u32,
    last: f64,
}

impl BackTaps {
    /// One more tap at `now` (seconds): how many there were in a row.
    fn tap(&mut self, now: f64) -> u32 {
        self.n = if self.n > 0 && now - self.last <= BACK_GAP { self.n + 1 } else { 1 };
        self.last = now;
        self.n
    }
}

impl App {
    fn new(ctx: &egui::Context, s: Settings, shots: Option<drive::Shots>) -> App {
        style(ctx);
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 4) - 1;
        let mut loader = loader::Loader::new(ctx, threads.max(2));
        // Thumbnails kept in memory: about 250 KB each.
        loader.thumb_cap = 600;
        let mut app = App {
            s,
            lib: Vec::new(),
            lib_ver: 0,
            groups: Vec::new(),
            groups_for: (View::Years, Filter::Both, u64::MAX),
            scan_rx: None,
            scan_started: None,
            scan_ms: None,
            scan_error: None,
            access: plat::has_access(),
            resumes: plat::resume_count(),
            loader,
            screen: Screen::Home,
            sel: BTreeSet::new(),
            sel_folders: BTreeSet::new(),
            viewer: None,
            show: None,
            setup: None,
            dialog: None,
            job: None,
            toast: None,
            reveal: None,
            shots,
            last_frame: Instant::now(),
            awake_on: false,
            started: Instant::now(),
            autostarted: false,
            back_taps: BackTaps::default(),
        };
        // The last library, at once; then a fresh look.
        if let Ok(t) = std::fs::read_to_string(plat::data_dir().join("index.tsv")) {
            app.lib = media::parse(&t);
            app.lib_ver += 1;
        }
        if app.access {
            app.rescan();
        }
        app
    }

    /// Reads the library again in the background (MediaStore on Android: well under a second).
    pub fn rescan(&mut self) {
        if self.scan_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.scan_rx = Some(rx);
        self.scan_started = Some(Instant::now());
        std::thread::spawn(move || {
            let _ = tx.send(plat::scan());
        });
    }

    pub fn scanning(&self) -> bool {
        self.scan_rx.is_some()
    }

    fn poll_scan(&mut self) {
        let Some(rx) = &self.scan_rx else { return };
        let Ok(r) = rx.try_recv() else { return };
        self.scan_rx = None;
        self.scan_ms = self.scan_started.map(|t| t.elapsed().as_millis());
        match r {
            Ok(items) => {
                self.scan_error = None;
                if items != self.lib {
                    let text = media::to_text(&items);
                    let p = plat::data_dir().join("index.tsv");
                    let tmp = p.with_extension("tmp");
                    if std::fs::write(&tmp, text).is_ok() {
                        let _ = std::fs::rename(&tmp, &p);
                    }
                    self.set_lib(items);
                }
            }
            Err(e) => self.scan_error = Some(e),
        }
    }

    pub fn set_lib(&mut self, items: Vec<Item>) {
        self.lib = items;
        self.lib_ver += 1;
        let ids: std::collections::HashSet<i64> = self.lib.iter().map(|i| i.id).collect();
        self.sel.retain(|i| ids.contains(i));
        if let Some(v) = &mut self.viewer {
            v.dirty = true;
        }
    }

    /// Groups of the current view and filter.
    pub fn ensure_groups(&mut self) {
        let want = (self.s.view, self.s.filter, self.lib_ver);
        if self.groups_for != want {
            self.groups = media::groups(&self.lib, self.s.view, self.s.filter);
            self.groups_for = want;
        }
    }

    pub fn item(&self, n: u32) -> &Item {
        &self.lib[n as usize]
    }

    pub fn by_id(&self, id: i64) -> Option<&Item> {
        self.lib.iter().find(|i| i.id == id)
    }

    pub fn toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.toast = Some((msg.into(), ctx.input(|i| i.time) + 3.0));
    }

    pub fn go(&mut self, s: Screen) {
        if self.screen == Screen::Show && s != Screen::Show {
            show::leave();
        }
        self.screen = s;
    }

    /// The Back button was tapped: goes back one step; the third quick tap closes Snapshots
    /// (never while files are being changed).
    pub fn back_tap(&mut self, ctx: &egui::Context) {
        let at_home = self.screen == Screen::Home && self.dialog.is_none() && self.sel.is_empty() && self.sel_folders.is_empty();
        let n = self.back_taps.tap(ctx.input(|i| i.time));
        if n >= 3 {
            if self.job.is_none() {
                close();
            }
            self.toast(ctx, "Still saving: Snapshots can be closed in a moment");
            return;
        }
        self.back();
        if n == 2 {
            self.toast(ctx, "Tap Back once more to close Snapshots");
        } else if at_home {
            self.toast(ctx, "Tap Back 2 more times to close Snapshots");
        }
    }

    /// Back one step.
    pub fn back(&mut self) {
        if self.dialog.is_some() {
            self.dialog = None;
            return;
        }
        if !self.sel.is_empty() || !self.sel_folders.is_empty() {
            self.sel.clear();
            self.sel_folders.clear();
            return;
        }
        match self.screen.clone() {
            Screen::Viewer => {
                if self.viewer.as_mut().is_some_and(|v| v.tool_back()) {
                    return;
                }
                if let Some(v) = self.viewer.take() {
                    self.reveal = v.current_id();
                    self.go(v.leave_to());
                } else {
                    self.go(Screen::Home);
                }
            }
            Screen::Show => {
                self.show = None;
                self.go(if self.setup.is_some() { Screen::ShowSetup } else { Screen::Home });
            }
            Screen::Group(_) | Screen::ShowSetup | Screen::Settings => {
                self.setup = None;
                self.go(Screen::Home);
            }
            Screen::Home => {}
        }
    }

    pub fn open_viewer(&mut self, lists: Vec<Group>, g: usize, pos: usize) {
        let from = self.screen.clone();
        self.viewer = Some(viewer::Viewer::new(lists, g, pos, from, self.s.view));
        self.go(Screen::Viewer);
    }
}

fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|st| {
        let v = &mut st.visuals;
        v.panel_fill = BG;
        v.window_fill = SURFACE;
        v.extreme_bg_color = BG;
        v.faint_bg_color = SURFACE;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT.linear_multiply(0.45);
        v.selection.stroke.color = ACCENT;
        v.hyperlink_color = ACCENT;
        v.widgets.inactive.weak_bg_fill = RAISED;
        v.widgets.inactive.bg_fill = RAISED;
        v.widgets.inactive.corner_radius = 10.0.into();
        v.widgets.hovered.corner_radius = 10.0.into();
        v.widgets.active.corner_radius = 10.0.into();
        v.widgets.noninteractive.corner_radius = 10.0.into();
        v.window_corner_radius = 16.0.into();
        st.spacing.button_padding = vec2(14.0, 9.0);
        st.spacing.item_spacing = vec2(8.0, 8.0);
        st.spacing.interact_size.y = 40.0;
        st.spacing.scroll.bar_width = 8.0;
        st.spacing.scroll.floating = true;
        st.interaction.tooltip_delay = 10.0;
        for (s, size) in [
            (egui::TextStyle::Body, 16.0),
            (egui::TextStyle::Button, 16.0),
            (egui::TextStyle::Small, 13.0),
            (egui::TextStyle::Heading, 22.0),
        ] {
            if let Some(f) = st.text_styles.get_mut(&s) {
                f.size = size;
            }
        }
    });
}

#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> = std::sync::OnceLock::new();

/// Space taken by the system bars, in points: [top, bottom, left, right]. Zero on desktop.
pub fn system_bars(ctx: &egui::Context) -> [f32; 4] {
    #[cfg(target_os = "android")]
    if let Some(a) = ANDROID_APP.get() {
        let r = a.content_rect();
        let ppp = ctx.pixels_per_point();
        let full = ctx.content_rect();
        let (w, h) = (full.width() * ppp, full.height() * ppp);
        if r.right > r.left && r.bottom > r.top {
            return [
                r.top as f32 / ppp,
                (h - r.bottom as f32).max(0.0) / ppp,
                r.left as f32 / ppp,
                (w - r.right as f32).max(0.0) / ppp,
            ];
        }
    }
    let _ = ctx;
    [0.0; 4]
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Back from the background (or a long stall): check access, refresh the library.
        let gap = self.last_frame.elapsed().as_secs_f32();
        self.last_frame = Instant::now();
        let r = plat::resume_count();
        if r != self.resumes || gap > 30.0 {
            self.resumes = r;
            let had = self.access;
            self.access = plat::has_access();
            if self.access {
                self.rescan();
            }
            if !had && self.access {
                self.loader.forget_all();
            }
        }
        self.poll_scan();
        self.loader.begin_frame();
        // Screen-size pictures match this screen (either way up).
        let long = ctx.content_rect().size().max_elem() * ctx.pixels_per_point();
        self.loader.screen_px = (long as u32).clamp(1280, 3200);
        ops::poll_job(self, &ctx);
        self.ensure_groups();
        if self.scanning() || self.loader.busy() || self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }

        // Photo frame on start (for a tablet on a charger).
        if !self.autostarted && self.access && !self.lib.is_empty() && self.shots.is_none() {
            self.autostarted = true;
            if self.s.slideshow.autostart {
                show::start(self, &ctx, None);
            }
        }

        // Real taps only: a Back button held down repeats, and must not count as three.
        let taps = ctx.input(|i| {
            let back = |e: &&egui::Event| matches!(e, egui::Event::Key { key: egui::Key::BrowserBack | egui::Key::Escape, pressed: true, repeat: false, .. });
            i.events.iter().filter(back).count()
        });
        for _ in 0..taps {
            self.back_tap(&ctx);
        }

        let full_screen = matches!(self.screen, Screen::Show | Screen::Viewer);
        let [top, bottom, left, right] = if full_screen { [0.0; 4] } else { system_bars(&ctx) };
        for (id, size, side) in [("bar_t", top, 0), ("bar_b", bottom, 1), ("bar_l", left, 2), ("bar_r", right, 3)] {
            if size > 0.5 {
                let p = match side {
                    0 => egui::Panel::top(id),
                    1 => egui::Panel::bottom(id),
                    2 => egui::Panel::left(id),
                    _ => egui::Panel::right(id),
                };
                p.exact_size(size).resizable(false).frame(egui::Frame::new().fill(SURFACE)).show_separator_line(false).show(ui, |_| {});
            }
        }

        if !self.access {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(24.0)).show(ui, |ui| permission(self, ui));
        } else {
            match self.screen.clone() {
                Screen::Home => grid::home(self, ui),
                Screen::Group(key) => grid::group_screen(self, ui, &key),
                Screen::Viewer => viewer::screen(self, ui),
                Screen::ShowSetup => show::setup_screen(self, ui),
                Screen::Show => show::screen(self, ui),
                Screen::Settings => settings_screen(self, ui),
            }
        }

        // Keep the screen awake? One place decides, from the setting.
        let playing = (self.screen == Screen::Show && self.show.is_some())
            || (self.screen == Screen::Viewer && self.viewer.as_ref().is_some_and(|v| v.playing()));
        let want = match self.s.awake {
            settings::Awake::Never => false,
            settings::Awake::Playing => playing,
            settings::Awake::Always => true,
        };
        if want != self.awake_on {
            plat::keep_screen_on(want);
            self.awake_on = want;
        }

        ops::dialogs(self, &ctx);
        draw_toast(self, &ctx);
        drive::step(self, &ctx);
    }
}

fn permission(app: &mut App, ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.18);
        ui.label(RichText::new("Snapshots").size(34.0).strong());
        ui.add_space(16.0);
        ui.label(
            RichText::new(
                "To show your photos and videos, and to rename, copy, move or delete them, \
                 Snapshots needs access to your files.\n\nOn the next screen, switch on \"Allow access to manage all files\", \
                 then come back.\n\nSnapshots has no internet access: nothing leaves this device.",
            )
            .size(17.0)
            .color(DIM),
        );
        ui.add_space(24.0);
        if ui.add(egui::Button::new(RichText::new("Allow access").size(19.0)).min_size(vec2(220.0, 52.0))).clicked() {
            plat::ask_access();
        }
        ui.add_space(10.0);
        if ui.button("I've allowed it").clicked() {
            app.access = plat::has_access();
            if app.access {
                app.rescan();
            }
        }
    });
}

fn settings_screen(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::top("set_top").frame(egui::Frame::new().fill(SURFACE).inner_margin(egui::Margin::symmetric(8, 6))).show(ui, |ui| {
        ui.horizontal(|ui| {
            if icons::button(ui, icons::Icon::Back).clicked() {
                app.back();
            }
            ui.label(RichText::new("Settings").size(20.0).strong());
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(16.0)).show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.set_max_width(640.0);
            ui.label(RichText::new("Thumbnail size").strong());
            ui.label(RichText::new("You can also pinch the grid with two fingers.").color(DIM).size(14.0));
            ui.horizontal_wrapped(|ui| {
                for (name, v) in [("Small", 80.0), ("Medium", 110.0), ("Large", 150.0), ("Extra large", 210.0)] {
                    let on = (grid::cell_size(app, 1000.0) - v).abs() < 1.0;
                    if ui.add(egui::Button::selectable(on, name).min_size(vec2(0.0, 44.0))).clicked() {
                        app.s.cell = v;
                        app.s.save();
                    }
                }
            });
            ui.add_space(18.0);
            ui.label(RichText::new("Keep the screen awake").strong());
            ui.horizontal_wrapped(|ui| {
                for (a, name) in [
                    (settings::Awake::Never, "Never"),
                    (settings::Awake::Playing, "During photo frame and videos"),
                    (settings::Awake::Always, "Always while Snapshots is open"),
                ] {
                    if ui.add(egui::Button::selectable(app.s.awake == a, name).min_size(vec2(0.0, 44.0))).clicked() {
                        app.s.awake = a;
                        app.s.save();
                    }
                }
            });
            ui.label(
                RichText::new(match app.s.awake {
                    settings::Awake::Never => "The screen goes to sleep as usual, even during the photo frame.",
                    settings::Awake::Playing => "The screen stays on while the photo frame runs or a video plays.",
                    settings::Awake::Always => "The screen stays on whenever Snapshots is on screen (handy on a charger).",
                })
                .color(DIM)
                .size(14.0),
            );
            ui.add_space(18.0);
            ui.label(RichText::new("Photo frame").strong());
            let ss = &app.s.slideshow;
            let what = if ss.folders.is_empty() { "all photos".to_string() } else { format!("{} folder(s)", ss.folders.len()) };
            ui.label(
                RichText::new(format!(
                    "Shows {what}, {} each, {}{}.",
                    settings::seconds_label(ss.seconds),
                    match ss.order {
                        settings::Order::Shuffle => "shuffled",
                        settings::Order::NewestFirst => "newest first",
                        settings::Order::OldestFirst => "oldest first",
                    },
                    if ss.autostart { ", starts when Snapshots opens" } else { "" }
                ))
                .color(DIM),
            );
            let mut offs = Vec::new();
            if ss.timer_min > 0 {
                offs.push(format!("after {}", settings::timer_label(ss.timer_min)));
            }
            if ss.off_at >= 0 {
                offs.push(format!("at {}", settings::hhmm(ss.off_at)));
            }
            if !offs.is_empty() {
                ui.label(RichText::new(format!("Turns off {}.", offs.join(" or "))).color(DIM));
            }
            if ui.add(egui::Button::new("Set up the photo frame…").min_size(vec2(0.0, 44.0))).clicked() {
                show::open_setup(app, None);
            }
            if plat::can_lock() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Snapshots may turn the screen off.").color(DIM));
                    if ui.add(egui::Button::new("Remove this permission").min_size(vec2(0.0, 40.0))).clicked() {
                        plat::remove_lock();
                    }
                });
                ui.label(RichText::new("Remove it before uninstalling Snapshots: Android asks for that first.").color(DIM).size(14.0));
            }
            ui.add_space(18.0);
            ui.label(RichText::new("Library").strong());
            let n_v = app.lib.iter().filter(|i| i.video).count();
            ui.label(
                RichText::new(format!(
                    "{} photos and {} videos{}",
                    app.lib.len() - n_v,
                    n_v,
                    app.scan_ms.map(|m| format!(", read in {m} ms")).unwrap_or_default()
                ))
                .color(DIM),
            );
            if ui.add_enabled(!app.scanning(), egui::Button::new("Refresh now").min_size(vec2(0.0, 44.0))).clicked() {
                app.rescan();
            }
            ui.add_space(18.0);
            ui.label(RichText::new("About").strong());
            ui.label(
                RichText::new(format!(
                    "Snapshots {VERSION}\nA quick photo and video viewer.\nNo internet access and no tracking: nothing leaves this device.\n\
                     Deleting is permanent (there is no bin)."
                ))
                .color(DIM),
            );
        });
    });
}

fn draw_toast(app: &mut App, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let Some((msg, until)) = &app.toast else { return };
    if now > *until {
        app.toast = None;
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(200));
    let r = ctx.content_rect();
    egui::Area::new(egui::Id::new("toast"))
        .order(egui::Order::Tooltip)
        .fixed_pos(egui::pos2(r.center().x, r.bottom() - 120.0))
        .pivot(egui::Align2::CENTER_CENTER)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new().fill(Color32::from_black_alpha(220)).corner_radius(20.0).inner_margin(egui::Margin::symmetric(18, 10)).show(
                ui,
                |ui| {
                    ui.set_max_width(r.width() * 0.8);
                    ui.label(RichText::new(msg.as_str()).color(Color32::WHITE));
                },
            );
        });
}

/// Writes a line to logcat (tag Snapshots) or stderr.
pub fn log(msg: &str) {
    #[cfg(target_os = "android")]
    {
        unsafe extern "C" {
            fn __android_log_write(prio: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
        }
        let text = std::ffi::CString::new(msg.replace('\0', " ")).unwrap_or_default();
        unsafe { __android_log_write(4, c"Snapshots".as_ptr(), text.as_ptr()) };
    }
    #[cfg(not(target_os = "android"))]
    eprintln!("{msg}");
}

/// The photo frame's timer or "turn off at" time was reached: stop, turn the screen off (if the
/// user allowed it) and close Snapshots.
pub fn power_off(app: &mut App) {
    app.show = None;
    show::leave();
    plat::keep_screen_on(false);
    let locked = plat::lock_now();
    log(&format!("photo frame stopped (timer / time); screen off: {locked}"));
    if app.shots.is_some() {
        plat::test_on_top(false);
    }
    #[cfg(target_os = "android")]
    exit_now();
    #[cfg(not(target_os = "android"))]
    std::process::exit(0);
}

/// Closes Snapshots (Back tapped three times).
fn close() -> ! {
    show::leave();
    plat::keep_screen_on(false);
    #[cfg(target_os = "android")]
    exit_now();
    #[cfg(not(target_os = "android"))]
    std::process::exit(0);
}

/// Ends the process at once (Android: threads attached to the Java VM crash during normal teardown).
#[cfg(target_os = "android")]
pub fn exit_now() -> ! {
    unsafe extern "C" {
        fn _exit(code: i32) -> !;
    }
    // Close the window first: Android 10 restarts an app that dies while on top.
    #[cfg(target_os = "android")]
    {
        plat::close_window();
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    unsafe { _exit(0) }
}

/// Desktop entry point (main.rs).
pub fn run() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    run_with(args, eframe::NativeOptions::default())
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    if let Some(p) = app.internal_data_path() {
        plat::set_data_dir(p);
    }
    let _ = ANDROID_APP.set(app.clone());
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("{info}\n{}", std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(plat::data_dir().join("last-panic.txt"), &msg);
        log(&msg);
    }));
    if let Err(e) = plat::init(app.vm_as_ptr(), app.activity_as_ptr()) {
        log(&format!("bridge: {e}"));
    }
    // Test driver: arguments from shots-args.txt (deleted, so it runs once).
    let req = plat::data_dir().join("shots-args.txt");
    let mut args = vec!["Snapshots".to_string()];
    if let Ok(line) = std::fs::read_to_string(&req) {
        let _ = std::fs::remove_file(&req);
        args.extend(line.split_whitespace().map(String::from));
        plat::test_on_top(true);
        if !args.iter().any(|a| a == "--shots") {
            args.push("--shots".into());
            args.push(plat::data_dir().join("shots").to_string_lossy().into_owned());
        }
    }
    // File-operation self-test: Pictures/SnapshotsTest only, cleaned up afterwards. It runs on its
    // own thread while the app runs as usual, like the real buttons do: on Android 10 the media
    // scanner answers on the main thread, which waits on this one until the app is running.
    if args.iter().any(|a| a == "fileops") {
        args = vec!["Snapshots".to_string()];
        std::thread::spawn(|| {
            let out = plat::data_dir().join("shots");
            let _ = std::fs::create_dir_all(&out);
            let report = selftest::fileops();
            let _ = std::fs::write(out.join("fileops.txt"), &report);
            log(&report);
            plat::test_on_top(false);
            exit_now();
        });
    }
    let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    if let Err(e) = run_with(args, options) {
        log(&format!("eframe: {e}"));
    }
    exit_now();
}

fn run_with(args: Vec<String>, base: eframe::NativeOptions) -> eframe::Result {
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    #[cfg(not(target_os = "android"))]
    if let Some(r) = arg("--root") {
        plat::set_root(r.into());
    }
    let mut s = Settings::load();
    let shots = arg("--shots").map(|dir| {
        s = Settings::default();
        drive::Shots::new(dir.into(), arg("--steps"), arg("--prefix").unwrap_or_default())
    });
    let mut size = [1100.0f32, 760.0];
    if let Some(v) = arg("--size") {
        if let Some((w, h)) = v.split_once('x') {
            size = [w.parse().unwrap_or(size[0]), h.parse().unwrap_or(size[1])];
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Snapshots").with_inner_size(size),
        ..base
    };
    eframe::run_native("Snapshots", options, Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, s, shots)))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_quick_back_taps() {
        let mut b = BackTaps::default();
        assert_eq!([b.tap(10.0), b.tap(10.5), b.tap(11.0)], [1, 2, 3]);
        let mut b = BackTaps::default();
        assert_eq!([b.tap(10.0), b.tap(11.0), b.tap(14.0), b.tap(15.0)], [1, 2, 1, 2]);
    }
}
