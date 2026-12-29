//! Test driver: `--shots <dir> [--steps a,b] [--prefix p]` walks through the screens, saves a
//! screenshot of each and writes timings (library read, first thumbnail, video first frame) to
//! `metrics.txt`. On Android the arguments come from `shots-args.txt` in the app's data folder.
//! No real touches or keys are used.

use crate::adjust::Look;
use crate::media::{Filter, View};
use crate::ops::Dialog;
use crate::{App, Screen, show};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct Shots {
    dir: PathBuf,
    prefix: String,
    only: Option<Vec<String>>,
    step: usize,
    frame: u32,
    waiting: Option<Arc<Mutex<bool>>>,
    log: Vec<String>,
}

impl Shots {
    pub fn new(dir: PathBuf, steps: Option<String>, prefix: String) -> Shots {
        let _ = std::fs::create_dir_all(&dir);
        let only = steps.map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
        Shots { dir, prefix, only, step: 0, frame: 0, waiting: None, log: Vec::new() }
    }
}

type Setup = fn(&mut App, &egui::Context);

fn first_group(app: &mut App, view: View) -> Option<usize> {
    app.s.view = view;
    app.ensure_groups();
    if app.groups.is_empty() { None } else { Some(0) }
}

fn open_first(app: &mut App, video: bool) {
    app.s.filter = Filter::Both;
    if first_group(app, View::Years).is_none() {
        return;
    }
    for (gi, g) in app.groups.clone().iter().enumerate() {
        if let Some(pos) = g.items.iter().position(|&n| app.lib[n as usize].video == video) {
            app.screen = Screen::Group(g.key.clone());
            let lists = app.groups.clone();
            app.open_viewer(lists, gi, pos);
            return;
        }
    }
}

/// Crops the picture shown in the viewer (left 10%, top 20%, right 30%, bottom 10% off).
fn crop_now(a: &mut App, replace: bool) {
    let Some(v) = &mut a.viewer else { return };
    v.crop = None;
    let Some(id) = v.current_id() else { return };
    let Some(it) = a.by_id(id).cloned() else { return };
    let log = format!("crop {} ({} x {}) -> {}", it.path, it.w, it.h, if replace { "replace".to_string() } else { crate::ops::crop_copy_path(&it) });
    crate::ops::crop(a, it, [0.1, 0.2, 0.7, 0.9], replace);
    if let Some(sh) = a.shots.as_mut() {
        sh.log.push(log);
    }
}

/// Opens the colours screen on the picture shown.
fn adjust_now(a: &mut App, ctx: &egui::Context, look: Look, asking: bool) {
    a.dialog = None;
    let Some(it) = a.viewer.as_ref().and_then(|v| v.current()).map(|n| a.item(n).clone()) else { return };
    if let Some(v) = &mut a.viewer {
        v.start_adjust(ctx, &it, look);
        v.adjust.as_mut().unwrap().asking = asking;
    }
}

/// Saves the picture shown as a negative.
fn adjust_save(a: &mut App, replace: bool) {
    let Some(it) = a.viewer.as_ref().and_then(|v| v.current()).map(|n| a.item(n).clone()) else { return };
    if let Some(v) = &mut a.viewer {
        v.adjust = None;
    }
    crate::ops::adjust(a, it, Look { negative: true, ..Default::default() }.matrix(), replace);
}

const STEPS: &[(&str, Setup)] = &[
    ("years", |a, _| {
        a.s.view = View::Years;
        a.go(Screen::Home);
    }),
    ("folders", |a, _| a.s.view = View::Folders),
    ("timeline", |a, _| a.s.view = View::All),
    ("videos_only", |a, _| a.s.filter = Filter::Videos),
    ("year_grid", |a, _| {
        a.s.filter = Filter::Both;
        if first_group(a, View::Years).is_some() {
            let k = a.groups[0].key.clone();
            a.go(Screen::Group(k));
        }
    }),
    ("viewer_photo", |a, _| {
        open_first(a, false);
        if let Some(v) = &mut a.viewer {
            v.chrome = true;
        }
    }),
    ("viewer_next", |a, _| {
        if let Some(v) = &mut a.viewer {
            v.chrome = false;
            v.drive_step(1);
        }
    }),
    ("viewer_next_group", |a, ctx| {
        let now = ctx.input(|i| i.time);
        if let Some(v) = &mut a.viewer {
            v.drive_group(1, now);
        }
    }),
    ("viewer_zoom", |a, _| {
        if let Some(v) = &mut a.viewer {
            v.drive_zoom(2.5);
        }
    }),
    ("viewer_info", |a, _| {
        if let Some(id) = a.viewer.as_ref().and_then(|v| v.current()).map(|n| a.lib[n as usize].id) {
            a.dialog = Some(Dialog::Info(id));
        }
    }),
    ("viewer_crop", |a, _| {
        a.dialog = None;
        if let Some(v) = &mut a.viewer {
            if let Some(id) = v.current_id() {
                v.drive_crop(id, [0.15, 0.2, 0.8, 0.75], 0, false);
            }
        }
    }),
    ("crop_ask", |a, _| {
        if let Some(v) = &mut a.viewer {
            if let Some(id) = v.current_id() {
                v.drive_crop(id, [0.15, 0.2, 0.8, 0.75], 0, true);
            }
        }
    }),
    // Only on request (they change files: use a test folder): save the crop as a new copy, then
    // crop that copy again over itself.
    ("crop_do_copy", |a, _| crop_now(a, false)),
    ("crop_do_replace", |a, _| crop_now(a, true)),
    ("viewer_tools", |a, _| {
        a.dialog = None;
        if let Some(v) = &mut a.viewer {
            v.crop = None;
            v.drive_zoom(1.0);
            v.chrome = true;
            v.tools = true;
        }
    }),
    ("adjust", |a, ctx| adjust_now(a, ctx, Look { brightness: 10, contrast: 20, colour: 60, warmth: 35, ..Default::default() }, false)),
    ("adjust_bw", |a, ctx| adjust_now(a, ctx, Look { bw: true, ..Default::default() }, false)),
    ("adjust_negative", |a, ctx| adjust_now(a, ctx, Look { negative: true, ..Default::default() }, false)),
    ("adjust_ask", |a, ctx| adjust_now(a, ctx, Look { bw: true, ..Default::default() }, true)),
    // Only on request, like crop_do: a negative as a new copy, then over the picture itself.
    ("adjust_do_copy", |a, _| adjust_save(a, false)),
    ("adjust_do_replace", |a, _| adjust_save(a, true)),
    ("viewer_pinch_back", |a, _| {
        // Pinch in at full size and let go: back to the grid of the folder shown now.
        a.dialog = None;
        if let Some(v) = &mut a.viewer {
            v.crop = None;
            v.adjust = None;
            v.tools = false;
            v.drive_zoom(1.0);
            v.drive_pinch(0.6);
        }
    }),
    ("viewer_video", |a, _| {
        a.dialog = None;
        a.viewer = None;
        open_first(a, true);
    }),
    ("video_buttons", |a, _| {
        if let Some(v) = &mut a.viewer {
            v.chrome = true;
        }
    }),
    ("select", |a, _| {
        a.viewer = None;
        if first_group(a, View::Folders).is_some() {
            let g = a.groups[0].clone();
            a.go(Screen::Group(g.key.clone()));
            a.sel = g.items.iter().take(3).map(|&n| a.lib[n as usize].id).collect();
        }
    }),
    ("move_dialog", |a, _| {
        let ids: Vec<i64> = a.sel.iter().copied().collect();
        a.dialog = Some(Dialog::dest(ids, true));
    }),
    ("rename_dialog", |a, _| {
        let first = a.sel.iter().next().and_then(|&id| a.by_id(id)).cloned();
        if let Some(it) = first {
            a.dialog = Some(Dialog::rename(&it));
        }
    }),
    ("delete_dialog", |a, _| {
        let ids: Vec<i64> = a.sel.iter().copied().collect();
        a.dialog = Some(Dialog::delete(ids));
    }),
    ("folder_select", |a, _| {
        a.dialog = None;
        a.sel.clear();
        if first_group(a, View::Folders).is_some() {
            a.go(Screen::Home);
            a.sel_folders = a.groups.iter().take(2).map(|g| g.key.clone()).collect();
        }
    }),
    ("frame_setup", |a, _| {
        let f: Vec<String> = a.sel_folders.iter().cloned().collect();
        a.sel_folders.clear();
        show::open_setup(a, Some(f));
    }),
    ("slideshow", |a, ctx| {
        a.s.slideshow.seconds = 5;
        show::start(a, ctx, None);
    }),
    ("slideshow_next", |_, _| {}),
    ("back_twice", |a, ctx| {
        a.show = None;
        a.go(Screen::Home);
        a.back_tap(ctx);
        a.back_tap(ctx);
    }),
    ("settings", |a, _| {
        a.show = None;
        a.go(Screen::Settings);
    }),
    ("permission", |a, _| a.access = false),
    // Only on request (--steps back_test): opens a photo and waits ~8 s, so a Back key can be sent
    // from outside; the shot shows where Back went.
    ("back_test", |a, _| {
        a.access = true;
        open_first(a, false);
        if let Some(v) = &mut a.viewer {
            v.chrome = true;
        }
    }),
];

pub fn step(app: &mut App, ctx: &egui::Context) {
    let waiting_for_library = (app.scanning() || app.lib.is_empty()) && app.started.elapsed().as_secs() < 20;
    let Some(sh) = app.shots.as_mut() else { return };
    ctx.request_repaint();
    if let Some(flag) = &sh.waiting {
        if *flag.lock().unwrap() {
            sh.waiting = None;
            sh.step += 1;
            sh.frame = 0;
        }
        return;
    }
    while sh.step < STEPS.len() && sh.frame == 0 {
        let n = STEPS[sh.step].0;
        let skip = match &sh.only {
            Some(l) => !l.iter().any(|x| x == n),
            None => n == "back_test" || n.contains("_do_"),
        };
        if !skip {
            break;
        }
        sh.step += 1;
    }
    if sh.step >= STEPS.len() {
        finish(app, ctx);
        return;
    }
    // Wait for the library before the first step that runs (also when only some steps run).
    if sh.log.is_empty() && sh.frame == 0 && waiting_for_library {
        return;
    }
    let (name, setup) = STEPS[sh.step];
    if sh.frame == 0 {
        setup(app, ctx);
        let sh = app.shots.as_mut().unwrap();
        sh.log.push(format!("{name}: start"));
    }
    let sh = app.shots.as_mut().unwrap();
    sh.frame += 1;
    let f = sh.frame;
    let video_ok = app.viewer.as_ref().and_then(|v| v.video.as_ref()).map(|v| v.state().has_frame).unwrap_or(false);
    let ready = match name {
        "viewer_video" => (f >= 30 && video_ok) || f >= 480,
        "video_buttons" => f >= 90,
        "slideshow" => f >= 120,
        "slideshow_next" => f >= 420,
        "back_test" => app.started.elapsed().as_secs() >= 12 && f >= 60,
        n if n.contains("_do_") => (f >= 30 && app.job.is_none() && !app.scanning() && !app.loader.busy()) || f >= 600,
        n if n.starts_with("adjust") => (f >= 20 && app.viewer.as_ref().and_then(|v| v.adjust.as_ref()).is_none_or(|a| a.ready())) || f >= 360,
        _ => (f >= 20 && !app.loader.busy() && !app.scanning()) || f >= 360,
    };
    if !ready {
        return;
    }
    if name == "viewer_video" {
        let first = app.viewer.as_ref().and_then(|v| v.video.as_ref()).and_then(|v| v.first_frame());
        let sh = app.shots.as_mut().unwrap();
        sh.log.push(format!("video first frame: {}", first.map(|d| format!("{} ms", d.as_millis())).unwrap_or("none".into())));
    }
    let sh = app.shots.as_mut().unwrap();
    let path = sh.dir.join(format!("{}{:02}_{name}.png", sh.prefix, sh.step + 1));
    let flag = Arc::new(Mutex::new(false));
    let f2 = flag.clone();
    ctx.request_screenshot(move |img| {
        let [w, h] = img.size;
        let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b(), 255]).collect();
        if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
            let _ = buf.save(&path);
        }
        *f2.lock().unwrap() = true;
    });
    sh.waiting = Some(flag);
}

fn finish(app: &mut App, _ctx: &egui::Context) {
    let sh = app.shots.as_mut().unwrap();
    let mut m = sh.log.clone();
    m.push(format!("items: {}", app.lib.len()));
    m.push(format!("library read: {} ms", app.scan_ms.map(|x| x.to_string()).unwrap_or("-".into())));
    m.push(format!(
        "first thumbnail after start: {}",
        app.loader.first_thumb_at.map(|t| format!("{} ms", t.duration_since(app.started).as_millis())).unwrap_or("-".into())
    ));
    let _ = std::fs::write(sh.dir.join(format!("{}metrics.txt", sh.prefix)), m.join("\n") + "\n");
    app.shots = None;
    show::leave();
    crate::plat::test_on_top(false);
    #[cfg(target_os = "android")]
    crate::exit_now();
    #[cfg(not(target_os = "android"))]
    _ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}
