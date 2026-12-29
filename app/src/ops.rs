//! Rename, copy, move, delete (permanent: there is no bin), rotate, crop and info. File work runs on a
//! background thread with a progress bar, then the library is read again.

use crate::media::{self, Item};
use crate::{ACCENT, App, DANGER, DIM, RAISED, plat};
use egui::{RichText, vec2};
use std::sync::{Arc, Mutex};

pub enum Dialog {
    Delete(Vec<i64>),
    Rename { id: i64, text: String, ext: String, err: String },
    Dest { ids: Vec<i64>, mv: bool, filter: String, new_folder: String, err: String },
    Info(i64),
}

impl Dialog {
    pub fn delete(ids: Vec<i64>) -> Dialog {
        Dialog::Delete(ids)
    }
    pub fn rename(item: &Item) -> Dialog {
        let name = item.name();
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
            _ => (name.to_string(), String::new()),
        };
        Dialog::Rename { id: item.id, text: stem, ext, err: String::new() }
    }
    pub fn dest(ids: Vec<i64>, mv: bool) -> Dialog {
        Dialog::Dest { ids, mv, filter: String::new(), new_folder: String::new(), err: String::new() }
    }
}

#[derive(Default)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub current: String,
    pub errors: Vec<String>,
    pub finished: bool,
}

pub struct Job {
    pub what: String,
    pub p: Arc<Mutex<Progress>>,
    /// Pictures to drop from memory when done (rotated items).
    forget: Vec<i64>,
    /// Said when it worked (else "<what>: n done").
    done_msg: Option<String>,
}

/// A target path that doesn't exist yet: "name.jpg", else "name (1).jpg", "name (2).jpg", ...
pub fn free_path(dir: &str, name: &str) -> String {
    let p = format!("{dir}/{name}");
    if !std::path::Path::new(&p).exists() {
        return p;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for k in 1.. {
        let p = format!("{dir}/{stem} ({k}){ext}");
        if !std::path::Path::new(&p).exists() {
            return p;
        }
    }
    unreachable!()
}

fn start(app: &mut App, what: &str, items: Vec<Item>, forget: Vec<i64>, work: impl Fn(&Item) -> Result<(), String> + Send + 'static) {
    let p = Arc::new(Mutex::new(Progress { total: items.len(), ..Default::default() }));
    let p2 = p.clone();
    std::thread::spawn(move || {
        for it in items {
            p2.lock().unwrap().current = it.name().to_string();
            let r = work(&it);
            let mut g = p2.lock().unwrap();
            g.done += 1;
            if let Err(e) = r {
                g.errors.push(format!("{}: {e}", it.name()));
            }
        }
        p2.lock().unwrap().finished = true;
    });
    app.job = Some(Job { what: what.to_string(), p, forget, done_msg: None });
}

pub fn poll_job(app: &mut App, ctx: &egui::Context) {
    let Some(job) = &app.job else { return };
    let (finished, done, errors) = {
        let g = job.p.lock().unwrap();
        (g.finished, g.done, g.errors.clone())
    };
    if !finished {
        return;
    }
    let what = job.what.clone();
    let done_msg = job.done_msg.clone();
    for id in job.forget.clone() {
        app.loader.forget(id);
    }
    app.job = None;
    app.sel.clear();
    app.rescan();
    if errors.is_empty() {
        if let Some(m) = done_msg {
            app.toast(ctx, m);
        } else if what != "Rotating" {
            app.toast(ctx, format!("{what}: {done} done"));
        }
    } else {
        let first = errors.iter().take(3).cloned().collect::<Vec<_>>().join("\n");
        app.toast(ctx, format!("{} of {done} didn't work:\n{first}", errors.len()));
    }
}

pub fn rotate(app: &mut App, item: Item) {
    if app.job.is_some() {
        return;
    }
    let id = item.id;
    start(app, "Rotating", vec![item], vec![id], |it| plat::rotate(it, true));
}

/// Kinds a cropped picture can be written back as (others are saved as a new JPEG).
pub fn can_replace(item: &Item) -> bool {
    let e = item.name().rsplit('.').next().unwrap_or("").to_lowercase();
    !item.video && matches!(e.as_str(), "jpg" | "jpeg" | "png" | "webp")
}

/// Where a changed copy goes: "name (cropped).ext" (or "adjusted") beside the original (a free name).
pub fn copy_path(item: &Item, word: &str) -> String {
    let name = item.name();
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let ext = if can_replace(item) { ext.to_string() } else { ".jpg".to_string() };
    free_path(item.folder(), &format!("{stem} ({word}){ext}"))
}

pub fn crop_copy_path(item: &Item) -> String {
    copy_path(item, "cropped")
}

/// Crops `item` to `r` (0..1 of the upright picture), as a new copy or over the original.
pub fn crop(app: &mut App, item: Item, r: [f32; 4], replace: bool) {
    change(app, item, "Cropping", "cropped", replace, move |it, dst| plat::crop(it, dst, r));
}

/// Changes the colours of `item` by a colour matrix, as a new copy or over the original.
pub fn adjust(app: &mut App, item: Item, m: crate::adjust::Matrix, replace: bool) {
    change(app, item, "Adjusting", "adjusted", replace, move |it, dst| plat::adjust(it, dst, m));
}

fn change(app: &mut App, item: Item, what: &str, word: &str, replace: bool, work: impl Fn(&Item, &str) -> Result<(), String> + Send + 'static) {
    if app.job.is_some() {
        return;
    }
    let id = item.id;
    let dst = if replace && can_replace(&item) { item.path.clone() } else { copy_path(&item, word) };
    let msg = if dst == item.path {
        format!("The original was replaced with the {word} picture")
    } else {
        format!("Saved as \"{}\" beside the original", media::folder_name(&dst))
    };
    let forget = if dst == item.path { vec![id] } else { vec![] };
    start(app, what, vec![item], forget, move |it| work(it, &dst));
    if let Some(j) = &mut app.job {
        j.done_msg = Some(msg);
    }
}

fn items_of(app: &App, ids: &[i64]) -> Vec<Item> {
    app.lib.iter().filter(|i| ids.contains(&i.id)).cloned().collect()
}

fn wide(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Button::new(text).min_size(vec2(120.0, 46.0)))
}

pub fn dialogs(app: &mut App, ctx: &egui::Context) {
    // Progress of file work.
    if let Some(job) = &app.job {
        let g = job.p.lock().unwrap();
        let (done, total, cur) = (g.done, g.total, g.current.clone());
        drop(g);
        let what = job.what.clone();
        if total > 1 || what != "Rotating" {
            egui::Modal::new(egui::Id::new("job")).show(ctx, |ui| {
                ui.set_width(320.0f32.min(ctx.content_rect().width() - 60.0));
                ui.label(RichText::new(format!("{what}… {done} of {total}")).size(18.0));
                ui.add(egui::ProgressBar::new(if total > 0 { done as f32 / total as f32 } else { 0.0 }).animate(true));
                ui.add(egui::Label::new(RichText::new(cur).color(DIM).size(14.0)).truncate());
                ui.label(RichText::new("Please wait; leaving Snapshots now could leave this half done.").color(DIM).size(13.0));
            });
        }
        return;
    }
    let Some(mut d) = app.dialog.take() else { return };
    let w = 400.0f32.min(ctx.content_rect().width() - 40.0);
    let mut keep = true;
    match &mut d {
        Dialog::Delete(ids) => {
            let n = ids.len();
            let r = egui::Modal::new(egui::Id::new("del")).show(ctx, |ui| {
                ui.set_width(w);
                let what = if n == 1 { "this item".to_string() } else { format!("these {n} items") };
                ui.label(RichText::new(format!("Delete {what}?")).size(20.0).strong());
                ui.label(RichText::new("They are deleted for good: there is no bin and no undo.").color(DIM));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Delete").color(egui::Color32::WHITE)).fill(DANGER).min_size(vec2(120.0, 46.0))).clicked() {
                        let items = items_of(app, ids);
                        start(app, "Deleting", items, vec![], |it| plat::delete(it));
                        keep = false;
                    }
                    if wide(ui, "Cancel").clicked() {
                        keep = false;
                    }
                });
            });
            if r.should_close() {
                keep = false;
            }
        }
        Dialog::Rename { id, text, ext, err } => {
            let id = *id;
            let r = egui::Modal::new(egui::Id::new("ren")).show(ctx, |ui| {
                ui.set_width(w);
                ui.label(RichText::new("Rename").size(20.0).strong());
                ui.horizontal(|ui| {
                    let te = ui.add(egui::TextEdit::singleline(text).desired_width(w - 80.0).font(egui::TextStyle::Body));
                    if !te.has_focus() && ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new("ren_focus")).is_none()) {
                        te.request_focus();
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("ren_focus"), true));
                    }
                    ui.label(ext.as_str());
                });
                if !err.is_empty() {
                    ui.label(RichText::new(err.as_str()).color(DANGER));
                }
                ui.horizontal(|ui| {
                    if wide(ui, "Rename").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let name = text.trim();
                        if name.is_empty() || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
                            *err = "Names can't be empty or use / \\ : * ? \" < > |".into();
                        } else if let Some(it) = app.by_id(id).cloned() {
                            let to = format!("{}/{name}{ext}", it.folder());
                            if to == it.path {
                                keep = false;
                            } else if std::path::Path::new(&to).exists() {
                                *err = "There's already a file with that name here.".into();
                            } else {
                                start(app, "Renaming", vec![it], vec![], move |i| plat::move_file(&i.path, &to));
                                keep = false;
                            }
                        }
                    }
                    if wide(ui, "Cancel").clicked() {
                        keep = false;
                    }
                });
            });
            if r.should_close() {
                keep = false;
            }
            if !keep {
                ctx.data_mut(|d| d.remove::<bool>(egui::Id::new("ren_focus")));
            }
        }
        Dialog::Dest { ids, mv, filter, new_folder, err } => {
            let mv = *mv;
            let items = items_of(app, ids);
            let mut folders: Vec<String> = app.lib.iter().map(|i| i.folder().to_string()).collect();
            folders.sort_by_key(|f| f.to_lowercase());
            folders.dedup();
            let r = egui::Modal::new(egui::Id::new("dest")).show(ctx, |ui| {
                ui.set_width(w);
                let n = items.len();
                ui.label(RichText::new(format!("{} {n} item{} to…", if mv { "Move" } else { "Copy" }, if n == 1 { "" } else { "s" })).size(20.0).strong());
                ui.add(egui::TextEdit::singleline(filter).hint_text("Find a folder").desired_width(w));
                let f = filter.to_lowercase();
                let mut chosen: Option<String> = None;
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height() * 0.45).max(160.0)).show(ui, |ui| {
                    for folder in folders.iter().filter(|x| f.is_empty() || x.to_lowercase().contains(&f)) {
                        let same = mv && items.iter().all(|i| i.folder() == folder);
                        let mut txt = egui::text::LayoutJob::default();
                        let f1 = egui::TextFormat::simple(egui::FontId::proportional(16.0), crate::TEXT);
                        let f2 = egui::TextFormat::simple(egui::FontId::proportional(12.5), DIM);
                        txt.append(media::folder_name(folder), 0.0, f1);
                        txt.append(&format!("\n{}", media::nice_path(folder)), 0.0, f2);
                        let b = egui::Button::new(txt).fill(RAISED).min_size(vec2(w - 16.0, 50.0));
                        if ui.add_enabled(!same, b).clicked() {
                            chosen = Some(folder.clone());
                        }
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Or a new folder in {}:", media::nice_path(&plat::pictures_root()))).color(DIM).size(14.0));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(new_folder).hint_text("New folder name").desired_width(w - 130.0));
                    if ui.add_enabled(!new_folder.trim().is_empty(), egui::Button::new("Use it").min_size(vec2(100.0, 40.0))).clicked() {
                        let name = new_folder.trim();
                        if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
                            *err = "Folder names can't use / \\ : * ? \" < > |".into();
                        } else {
                            let dir = format!("{}/{name}", plat::pictures_root());
                            match plat::make_dir(&dir) {
                                Ok(()) => chosen = Some(dir),
                                Err(e) => *err = e,
                            }
                        }
                    }
                });
                if !err.is_empty() {
                    ui.label(RichText::new(err.as_str()).color(DANGER));
                }
                if wide(ui, "Cancel").clicked() {
                    keep = false;
                }
                if let Some(dir) = chosen {
                    let todo: Vec<Item> = items.iter().filter(|i| !(mv && i.folder() == dir)).cloned().collect();
                    let d2 = dir.clone();
                    start(app, if mv { "Moving" } else { "Copying" }, todo, vec![], move |i| {
                        let to = free_path(&d2, i.name());
                        if mv { plat::move_file(&i.path, &to) } else { plat::copy_file(&i.path, &to) }
                    });
                    keep = false;
                }
            });
            if r.should_close() {
                keep = false;
            }
        }
        Dialog::Info(id) => {
            let it = app.by_id(*id).cloned();
            let r = egui::Modal::new(egui::Id::new("info")).show(ctx, |ui| {
                ui.set_width(w);
                let Some(it) = it else {
                    keep = false;
                    return;
                };
                ui.label(RichText::new(it.name()).size(19.0).strong());
                egui::Grid::new("info_g").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
                    let mut row = |k: &str, v: String| {
                        ui.label(RichText::new(k).color(DIM));
                        ui.add(egui::Label::new(v).wrap());
                        ui.end_row();
                    };
                    row("Taken", media::date_time(it.taken));
                    row("Folder", media::nice_path(it.folder()));
                    let (sw, sh) = it.shown_size();
                    if sw > 0 {
                        row("Size", format!("{sw} × {sh} ({:.1} MP)", sw as f64 * sh as f64 / 1e6));
                    }
                    if it.video && it.dur_ms > 0 {
                        row("Length", media::duration(it.dur_ms));
                    }
                    row("File", media::bytes(it.size));
                    row("Type", it.mime.clone());
                });
                ui.add_space(6.0);
                if ui.add(egui::Button::new("Close").min_size(vec2(120.0, 44.0)).fill(ACCENT.linear_multiply(0.4))).clicked() {
                    keep = false;
                }
            });
            if r.should_close() {
                keep = false;
            }
        }
    }
    if keep && app.dialog.is_none() && app.job.is_none() {
        app.dialog = Some(d);
    }
}
