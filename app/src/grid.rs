//! The home screen (Years / Folders / Timeline), a year's or folder's grid, and the shared
//! thumbnail grid: only visible rows are drawn, the next screenful is preloaded, month headers,
//! pinch to change the size, long-press to select.

use crate::loader::Kind;
use crate::media::{self, Filter, Group, View};
use crate::{ACCENT, App, BG, DIM, RAISED, SURFACE, Screen, TEXT, ops, show};
use crate::icons::Icon;
use egui::{Color32, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};

const GAP: f32 = 3.0;
const HEADER: f32 = 46.0;

/// Grid cell size in points for a grid `width` wide.
pub fn cell_size(app: &App, width: f32) -> f32 {
    if app.s.cell > 0.0 {
        app.s.cell
    } else if width < 600.0 {
        100.0
    } else {
        150.0
    }
}

fn top_bar(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Panel::top(id.to_string())
        .frame(egui::Frame::new().fill(SURFACE).inner_margin(egui::Margin::symmetric(10, 6)))
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.set_min_height(46.0);
            add(ui);
        });
}

pub fn icon_button(ui: &mut egui::Ui, icon: Icon) -> egui::Response {
    crate::icons::button(ui, icon)
}

/// The ⋮ button and its menu.
pub fn menu_popup(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let resp = icon_button(ui, Icon::Menu);
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(230.0);
        add(ui);
    });
}

fn spinner_chip(app: &App, ui: &mut egui::Ui) {
    if app.scanning() {
        ui.add(egui::Spinner::new().size(16.0).color(DIM));
        ui.label(RichText::new("Updating…").color(DIM).size(14.0));
    }
}

fn filter_bar(app: &mut App, ui: &mut egui::Ui) {
    for (f, name) in [(Filter::Both, "Both"), (Filter::Photos, "Photos"), (Filter::Videos, "Videos")] {
        if ui.add(egui::Button::selectable(app.s.filter == f, name).min_size(vec2(0.0, 38.0))).clicked() {
            app.s.filter = f;
            app.s.save();
        }
    }
}

fn menu(app: &mut App, ui: &mut egui::Ui) {
    menu_popup(ui, |ui| {
        if ui.add(egui::Button::new("Photo frame…").min_size(vec2(200.0, 44.0))).clicked() {
            show::open_setup(app, None);
        }
        if ui.add_enabled(!app.scanning(), egui::Button::new("Refresh").min_size(vec2(200.0, 44.0))).clicked() {
            app.rescan();
        }
        if ui.add(egui::Button::new("Settings").min_size(vec2(200.0, 44.0))).clicked() {
            app.go(Screen::Settings);
        }
    });
}

/// A landscape tablet (wide screen): side rail instead of bottom tabs.
pub fn is_wide(ctx: &egui::Context) -> bool {
    let r = ctx.content_rect();
    r.width() > r.height() && r.width() >= 800.0
}

pub fn home(app: &mut App, ui: &mut egui::Ui) {
    let narrow = ui.ctx().content_rect().width() < 560.0;
    if !app.sel_folders.is_empty() {
        let n = app.sel_folders.len();
        top_bar(ui, "home_top", |ui| {
            ui.horizontal(|ui| {
                if icon_button(ui, Icon::Close).clicked() {
                    app.sel_folders.clear();
                }
                ui.label(RichText::new(format!("{n} folder{}", if n == 1 { "" } else { "s" })).size(18.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("▶  Photo frame").size(17.0)).fill(ACCENT.linear_multiply(0.5))).clicked() {
                        let f: Vec<String> = app.sel_folders.iter().cloned().collect();
                        app.sel_folders.clear();
                        show::open_setup(app, Some(f));
                    }
                });
            });
        });
    } else if !app.sel.is_empty() {
        selection_bar(app, ui, "home_top");
    } else {
        top_bar(ui, "home_top", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Snapshots").size(21.0).strong());
                spinner_chip(app, ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    menu(app, ui);
                    if !narrow {
                        ui.add_space(6.0);
                        ui.scope(|ui| {
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| filter_bar(app, ui));
                        });
                    }
                });
            });
            if narrow {
                ui.horizontal(|ui| filter_bar(app, ui));
            }
        });
    }

    let mut tab = |app: &mut App, ui: &mut egui::Ui, v: View, size: egui::Vec2| {
        let label = match v {
            View::All => "Timeline",
            _ => v.label(),
        };
        let on = app.s.view == v;
        let txt = RichText::new(label).size(16.0).color(if on { ACCENT } else { DIM });
        let b = egui::Button::new(txt).frame(on).fill(ACCENT.linear_multiply(0.12)).stroke(Stroke::NONE).min_size(size);
        if ui.add(b).clicked() && !on {
            app.s.view = v;
            app.sel.clear();
            app.sel_folders.clear();
            app.s.save();
        }
    };
    if is_wide(ui.ctx()) {
        // Landscape tablet: the tabs go down the left side, the pictures get the full height.
        egui::Panel::left("rail")
            .exact_size(150.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(SURFACE).inner_margin(egui::Margin::symmetric(8, 12)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for v in [View::Years, View::Folders, View::All] {
                    tab(app, ui, v, vec2(134.0, 52.0));
                }
                ui.add_space(18.0);
                let b = egui::Button::new(RichText::new("Photo frame").size(15.0).color(DIM)).frame(false).min_size(vec2(134.0, 46.0));
                if ui.add(b).clicked() {
                    show::open_setup(app, None);
                }
            });
    } else {
        egui::Panel::bottom("tabs").frame(egui::Frame::new().fill(SURFACE).inner_margin(egui::Margin::symmetric(6, 4))).show_separator_line(false).show(
            ui,
            |ui| {
                let w = (ui.available_width() - 12.0) / 3.0;
                ui.horizontal(|ui| {
                    for v in [View::Years, View::Folders, View::All] {
                        tab(app, ui, v, vec2(w, 48.0));
                    }
                });
            },
        );
    }

    egui::CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(ui, |ui| {
        app.ensure_groups();
        if app.lib.is_empty() {
            empty(app, ui);
            return;
        }
        match app.s.view {
            View::Years | View::Folders => tiles(app, ui),
            View::All => {
                let list: Vec<u32> = app.groups.iter().flat_map(|g| g.items.iter().copied()).collect();
                if list.is_empty() {
                    nothing_here(app, ui);
                    return;
                }
                if let Some(pos) = media_grid(app, ui, &list, "timeline") {
                    let lists = app.groups.clone();
                    app.open_viewer(lists, 0, pos);
                }
            }
        }
    });
}

fn empty(app: &App, ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.3);
        if app.scanning() {
            ui.add(egui::Spinner::new().size(36.0));
            ui.label(RichText::new("Finding your photos and videos…").color(DIM).size(17.0));
        } else if let Some(e) = &app.scan_error {
            ui.label(RichText::new(format!("Couldn't read the library:\n{e}")).color(DIM));
        } else {
            ui.label(RichText::new("No photos or videos found on this device.").color(DIM).size(17.0));
        }
    });
}

fn nothing_here(app: &App, ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.3);
        let what = match app.s.filter {
            Filter::Videos => "No videos here.",
            Filter::Photos => "No photos here.",
            Filter::Both => "Nothing here.",
        };
        ui.label(RichText::new(what).color(DIM).size(17.0));
    });
}

/// Year or folder tiles with a cover picture.
fn tiles(app: &mut App, ui: &mut egui::Ui) {
    if app.groups.is_empty() {
        nothing_here(app, ui);
        return;
    }
    let folders = app.s.view == View::Folders;
    let w = ui.available_width() - 16.0;
    let target = if w < 600.0 { 170.0 } else { 210.0 };
    let cols = ((w + 10.0) / (target + 10.0)).floor().max(2.0) as usize;
    let tw = (w - 10.0 * (cols - 1) as f32) / cols as f32;
    let th = tw + 52.0;
    let rows = app.groups.len().div_ceil(cols);
    let total = rows as f32 * (th + 10.0) + 16.0;
    // Covers are bigger than grid cells: sharper thumbnails.
    app.loader.thumb_px = if tw * ui.ctx().pixels_per_point() > 360.0 { 480 } else { 320 };
    // Two folders with the same name ("Download" on the phone and on the SD card): show where.
    let mut seen = std::collections::HashMap::new();
    for g in &app.groups {
        *seen.entry(g.title.clone()).or_insert(0) += 1;
    }
    let mut open = None;
    let id_salt = if folders { "tiles_f" } else { "tiles_y" };
    egui::ScrollArea::vertical().id_salt(id_salt).auto_shrink(false).show_viewport(ui, |ui, vp| {
        ui.set_height(total);
        let origin = ui.max_rect().min + vec2(8.0, 8.0);
        let first = ((vp.min.y - 8.0) / (th + 10.0)).floor().max(0.0) as usize;
        let last = (((vp.max.y + vp.height()) / (th + 10.0)).ceil() as usize).min(rows);
        for row in first..last {
            for c in 0..cols {
                let k = row * cols + c;
                let Some(g) = app.groups.get(k) else { break };
                let r = Rect::from_min_size(origin + vec2(c as f32 * (tw + 10.0), row as f32 * (th + 10.0)), vec2(tw, th));
                let cover = Rect::from_min_size(r.min, vec2(tw, tw));
                let resp = ui.interact(r, ui.scope_id().with(("tile", &g.key)), Sense::click());
                let selected = app.sel_folders.contains(&g.key);
                let first_item = app.lib[g.items[0] as usize].clone();
                let visible = r.max.y >= ui.clip_rect().min.y && r.min.y <= ui.clip_rect().max.y;
                let p = ui.painter();
                p.rect_filled(cover, 14.0, RAISED);
                if visible {
                    if let Some(t) = app.loader.get(&first_item, Kind::Thumb) {
                        let uv = square_uv(t.size_vec2());
                        egui::Image::new((t.id(), cover.size())).uv(uv).corner_radius(14.0).paint_at(ui, cover);
                    }
                } else {
                    app.loader.request(&first_item, Kind::Thumb);
                }
                let p = ui.painter();
                if selected {
                    p.rect_stroke(cover.shrink(1.5), 14.0, Stroke::new(4.0, ACCENT), StrokeKind::Inside);
                    check_mark(p, cover.right_top() + vec2(-20.0, 20.0), true);
                }
                let photos = g.items.iter().filter(|&&n| !app.lib[n as usize].video).count();
                let vids = g.items.len() - photos;
                let count = match (photos, vids) {
                    (p, 0) => format!("{p} photo{}", if p == 1 { "" } else { "s" }),
                    (0, v) => format!("{v} video{}", if v == 1 { "" } else { "s" }),
                    (p, v) => format!("{p} photos · {v} videos"),
                };
                let count = if folders && seen.get(&g.title).copied().unwrap_or(0) > 1 { format!("{count} · {}", g.sub) } else { count };
                p.text(cover.left_bottom() + vec2(2.0, 8.0), egui::Align2::LEFT_TOP, &g.title, egui::FontId::proportional(17.0), TEXT);
                p.text(cover.left_bottom() + vec2(2.0, 30.0), egui::Align2::LEFT_TOP, count, egui::FontId::proportional(13.0), DIM);
                if resp.secondary_clicked() && folders {
                    toggle(&mut app.sel_folders, &g.key);
                } else if resp.clicked() {
                    if !app.sel_folders.is_empty() && folders {
                        toggle(&mut app.sel_folders, &g.key);
                    } else {
                        open = Some(g.key.clone());
                    }
                }
            }
        }
    });
    if let Some(k) = open {
        app.go(Screen::Group(k));
    }
}

fn toggle(set: &mut std::collections::BTreeSet<String>, k: &str) {
    if !set.remove(k) {
        set.insert(k.to_string());
    }
}

fn check_mark(p: &egui::Painter, c: egui::Pos2, on: bool) {
    p.circle_filled(c, 13.0, if on { ACCENT } else { Color32::from_black_alpha(120) });
    p.circle_stroke(c, 13.0, Stroke::new(2.0, Color32::WHITE));
    if on {
        p.line_segment([c + vec2(-6.0, 0.0), c + vec2(-1.5, 5.0)], Stroke::new(2.5, Color32::WHITE));
        p.line_segment([c + vec2(-1.5, 5.0), c + vec2(6.5, -5.0)], Stroke::new(2.5, Color32::WHITE));
    }
}

/// UV rectangle that shows the middle square of a picture of `size`.
pub fn square_uv(size: egui::Vec2) -> Rect {
    if size.x > size.y {
        let f = size.y / size.x;
        Rect::from_min_max(pos2((1.0 - f) / 2.0, 0.0), pos2((1.0 + f) / 2.0, 1.0))
    } else {
        let f = size.x / size.y.max(1.0);
        Rect::from_min_max(pos2(0.0, (1.0 - f) / 2.0), pos2(1.0, (1.0 + f) / 2.0))
    }
}

pub fn group_screen(app: &mut App, ui: &mut egui::Ui, key: &str) {
    app.ensure_groups();
    let Some(gi) = app.groups.iter().position(|g| g.key == key) else {
        app.go(Screen::Home);
        return;
    };
    let g: Group = app.groups[gi].clone();
    if !app.sel.is_empty() {
        selection_bar(app, ui, "group_top");
    } else {
        top_bar(ui, "group_top", |ui| {
            ui.horizontal(|ui| {
                if icon_button(ui, Icon::Back).clicked() {
                    app.back();
                }
                ui.vertical(|ui| {
                    ui.add_space(2.0);
                    ui.label(RichText::new(&g.title).size(19.0).strong());
                    let sub = if g.sub.is_empty() { format!("{} items", g.items.len()) } else { format!("{} · {} items", g.sub, g.items.len()) };
                    ui.label(RichText::new(sub).size(13.0).color(DIM));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    menu_popup(ui, |ui| {
                        if ui.add(egui::Button::new("Slideshow of these").min_size(vec2(200.0, 44.0))).clicked() {
                            show::start(app, ui.ctx(), Some(g.items.clone()));
                        }
                        if app.s.view == View::Folders
                            && ui.add(egui::Button::new("Photo frame from this folder…").min_size(vec2(200.0, 44.0))).clicked()
                        {
                            show::open_setup(app, Some(vec![g.key.clone()]));
                        }
                        if ui.add(egui::Button::new("Select all").min_size(vec2(200.0, 44.0))).clicked() {
                            app.sel = g.items.iter().map(|&n| app.lib[n as usize].id).collect();
                        }
                    });
                    spinner_chip(app, ui);
                });
            });
        });
    }
    egui::CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(ui, |ui| {
        if let Some(pos) = media_grid(app, ui, &g.items, &format!("g:{key}")) {
            let lists = app.groups.clone();
            app.open_viewer(lists, gi, pos);
        }
    });
}

fn selection_bar(app: &mut App, ui: &mut egui::Ui, id: &str) {
    let n = app.sel.len();
    top_bar(ui, id, |ui| {
        ui.horizontal_wrapped(|ui| {
            if icon_button(ui, Icon::Close).clicked() {
                app.sel.clear();
            }
            ui.label(RichText::new(format!("{n} selected")).size(18.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ids: Vec<i64> = app.sel.iter().copied().collect();
                if ui.add(egui::Button::new(RichText::new("Delete").color(crate::DANGER))).clicked() {
                    app.dialog = Some(ops::Dialog::delete(ids.clone()));
                }
                if ui.button("Move").clicked() {
                    app.dialog = Some(ops::Dialog::dest(ids.clone(), true));
                }
                if ui.button("Copy").clicked() {
                    app.dialog = Some(ops::Dialog::dest(ids.clone(), false));
                }
                if ui.button("Share").clicked() {
                    let items: Vec<&media::Item> = app.lib.iter().filter(|i| app.sel.contains(&i.id)).collect();
                    crate::plat::share(&items);
                }
            });
        });
    });
}

/// Thumbnail grid of `list` (indices into the library) with month headers. Returns the position
/// tapped (to open), if any.
pub fn media_grid(app: &mut App, ui: &mut egui::Ui, list: &[u32], id: &str) -> Option<usize> {
    // Pinch (or Ctrl + wheel) changes the size.
    let w = ui.available_width();
    let zoom = ui.ctx().input(|i| i.zoom_delta());
    if (zoom - 1.0).abs() > 0.001 {
        app.s.cell = (cell_size(app, w) * zoom).clamp(56.0, 360.0);
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("cell_dirty"), true));
    } else if ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new("cell_dirty")).unwrap_or(false))
        && ui.ctx().input(|i| i.multi_touch().is_none() && !i.pointer.any_down())
    {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("cell_dirty"), false));
        app.s.save();
    }
    let cell0 = cell_size(app, w);
    let cols = ((w + GAP) / (cell0 + GAP)).floor().max(2.0) as usize;
    let cell = (w - GAP * (cols - 1) as f32) / cols as f32;
    // Thumbnails a little larger than the cell, from the system's cache sizes.
    let px = cell * ui.ctx().pixels_per_point();
    app.loader.thumb_px = if px <= 200.0 { 200 } else if px <= 320.0 { 320 } else { 480 };

    // Rows: (top, header title or item range).
    enum Row {
        Head(String),
        Cells(usize, usize),
    }
    let secs = media::months(&app.lib, list);
    let mut rows: Vec<(f32, Row)> = Vec::new();
    let mut y = 0.0;
    for (title, a, b) in secs {
        rows.push((y, Row::Head(title)));
        y += HEADER;
        let mut k = a;
        while k < b {
            let e = (k + cols).min(b);
            rows.push((y, Row::Cells(k, e)));
            y += cell + GAP;
            k = e;
        }
    }
    let total = y + 90.0;
    let row_h = |r: &Row| match r {
        Row::Head(_) => HEADER,
        Row::Cells(..) => cell + GAP,
    };

    let mut area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false);
    // Coming back from the viewer: make sure that photo is on screen.
    if let Some(rid) = app.reveal.take() {
        if let Some(k) = list.iter().position(|&n| app.lib[n as usize].id == rid) {
            if let Some((ry, _)) = rows.iter().find(|(_, r)| matches!(r, Row::Cells(a, b) if (*a..*b).contains(&k))) {
                let state = egui::scroll_area::State::load(ui.ctx(), ui.scope_id().with(id));
                let h = ui.available_height();
                let cur = state.map(|s| s.offset().y);
                let visible = cur.is_some_and(|c| *ry >= c && ry + cell <= c + h);
                if !visible {
                    area = area.vertical_scroll_offset((ry - h / 3.0).max(0.0));
                }
            }
        }
    }

    // Fast-scroll handle: a drag sets where the grid goes next frame.
    let fs = egui::Id::new(("fastscroll", id));
    if let Some(t) = ui.ctx().data_mut(|d| d.remove_temp::<f32>(fs.with("to"))) {
        area = area.vertical_scroll_offset(t);
    }
    let fs_dragging = ui.ctx().data(|d| d.get_temp::<bool>(fs.with("drag")).unwrap_or(false));
    let long = total > ui.available_height() * 3.0;
    if long {
        area = area.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    }

    let mut opened = None;
    let selecting = !app.sel.is_empty();
    let out = area.show_viewport(ui, |ui, vp| {
        ui.set_height(total);
        let origin = ui.max_rect().min;
        // First visible row (binary search on tops).
        let start = rows.partition_point(|(t, r)| t + row_h(r) < vp.min.y);
        for (top, row) in rows[start..].iter() {
            if *top > vp.max.y + vp.height() {
                break;
            }
            let ahead = *top > vp.max.y; // next screenful: preload only
            match row {
                Row::Head(title) => {
                    if !ahead {
                        ui.painter().text(
                            origin + vec2(12.0, top + HEADER * 0.55),
                            egui::Align2::LEFT_CENTER,
                            title,
                            egui::FontId::proportional(17.0),
                            TEXT,
                        );
                    }
                }
                Row::Cells(a, b) => {
                    for k in *a..*b {
                        let item = app.lib[list[k] as usize].clone();
                        if ahead {
                            app.loader.request(&item, Kind::Thumb);
                            continue;
                        }
                        let c = (k - a) as f32;
                        let r = Rect::from_min_size(origin + vec2(c * (cell + GAP), *top), vec2(cell, cell));
                        let resp = ui.interact(r, ui.scope_id().with(("cell", item.id)), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(r, 0.0, RAISED);
                        if let Some(t) = app.loader.get(&item, Kind::Thumb) {
                            egui::Image::new((t.id(), r.size())).uv(square_uv(t.size_vec2())).paint_at(ui, r);
                        } else if app.loader.failed(item.id, Kind::Thumb) {
                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, if item.video { "▶" } else { "?" }, egui::FontId::proportional(22.0), DIM);
                        }
                        let p = ui.painter();
                        if item.video {
                            let label = if item.dur_ms > 0 { format!("▶ {}", media::duration(item.dur_ms)) } else { "▶".into() };
                            let font = egui::FontId::proportional(12.5);
                            let g = p.layout_no_wrap(label, font, Color32::WHITE);
                            let br = Rect::from_min_size(r.right_bottom() - g.size() - vec2(12.0, 8.0), g.size() + vec2(8.0, 4.0));
                            p.rect_filled(br, CornerRadius::same(6), Color32::from_black_alpha(150));
                            p.galley(br.min + vec2(4.0, 2.0), g, Color32::WHITE);
                        }
                        let on = app.sel.contains(&item.id);
                        if on {
                            p.rect_filled(r, 0.0, ACCENT.linear_multiply(0.25));
                            p.rect_stroke(r.shrink(1.5), 0.0, Stroke::new(3.0, ACCENT), StrokeKind::Inside);
                        }
                        if selecting {
                            check_mark(p, r.left_top() + vec2(18.0, 18.0), on);
                        }
                        if resp.secondary_clicked() {
                            if !app.sel.remove(&item.id) {
                                app.sel.insert(item.id);
                            }
                        } else if resp.clicked() {
                            if selecting {
                                if !app.sel.remove(&item.id) {
                                    app.sel.insert(item.id);
                                }
                            } else {
                                opened = Some(k);
                            }
                        }
                    }
                }
            }
        }
        // Month bubble while scrolling.
        let now = ui.input(|i| i.time);
        let key = egui::Id::new(("scrolled", id));
        let last: (f32, f64) = ui.ctx().data(|d| d.get_temp(key)).unwrap_or((vp.min.y, -10.0));
        let moved_at = if (last.0 - vp.min.y).abs() > 2.0 { now } else { last.1 };
        ui.ctx().data_mut(|d| d.insert_temp(key, (vp.min.y, moved_at)));
        if now - moved_at < 1.0 && vp.min.y > HEADER && !fs_dragging {
            let title = rows[..start.min(rows.len())].iter().rev().find_map(|(_, r)| match r {
                Row::Head(t) => Some(t.clone()),
                _ => None,
            });
            if let Some(t) = title {
                let at = pos2(ui.clip_rect().center().x, ui.clip_rect().min.y + 30.0);
                let p = ui.painter();
                let g = p.layout_no_wrap(t, egui::FontId::proportional(16.0), Color32::WHITE);
                let r = Rect::from_center_size(at, g.size() + vec2(28.0, 14.0));
                p.rect_filled(r, CornerRadius::same(18), Color32::from_black_alpha(200));
                p.galley(r.min + vec2(14.0, 7.0), g, Color32::WHITE);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
    });

    // The handle: shown while scrolling (or held); drag it to fly through the years.
    let vis = out.inner_rect;
    let max_off = (total - vis.height()).max(1.0);
    if long {
        let now = ui.input(|i| i.time);
        let moved_at: f64 = ui.ctx().data(|d| d.get_temp::<(f32, f64)>(egui::Id::new(("scrolled", id)))).map(|x| x.1).unwrap_or(-10.0);
        if fs_dragging || now - moved_at < 1.8 {
            let track = Rect::from_min_max(pos2(vis.right() - 40.0, vis.top() + 10.0), pos2(vis.right() - 4.0, vis.bottom() - 10.0));
            let hh = 60.0;
            let off = out.state.offset().y;
            let hy = track.top() + (off / max_off).clamp(0.0, 1.0) * (track.height() - hh);
            let handle = Rect::from_min_size(pos2(track.right() - 22.0, hy), vec2(22.0, hh));
            let resp = ui.interact(handle.expand2(vec2(16.0, 10.0)), ui.scope_id().with(fs), Sense::drag());
            let held = resp.dragged() || resp.is_pointer_button_down_on();
            if resp.dragged() {
                if let Some(p) = resp.interact_pointer_pos() {
                    let f = ((p.y - track.top() - hh / 2.0) / (track.height() - hh)).clamp(0.0, 1.0);
                    ui.ctx().data_mut(|d| d.insert_temp(fs.with("to"), f * max_off));
                }
            }
            ui.ctx().data_mut(|d| d.insert_temp(fs.with("drag"), held));
            let p = ui.painter();
            p.rect_filled(handle, CornerRadius::same(11), if held { ACCENT } else { Color32::from_white_alpha(170) });
            for dy in [-6.0, 0.0, 6.0] {
                let c = handle.center() + vec2(0.0, dy);
                p.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], Stroke::new(1.5, Color32::from_black_alpha(160)));
            }
            if held {
                // Which month the grid is at, beside the handle.
                let at = rows.partition_point(|(t, r)| t + row_h(r) < off + 4.0);
                let title = rows[..(at + 1).min(rows.len())].iter().rev().find_map(|(_, r)| match r {
                    Row::Head(t) => Some(t.clone()),
                    _ => None,
                });
                if let Some(t) = title {
                    let g = p.layout_no_wrap(t, egui::FontId::proportional(20.0), Color32::WHITE);
                    let r = Rect::from_min_size(pos2(handle.left() - 22.0 - g.size().x - 32.0, handle.center().y - g.size().y / 2.0 - 10.0), g.size() + vec2(32.0, 20.0));
                    p.rect_filled(r, CornerRadius::same(22), Color32::from_black_alpha(215));
                    p.galley(r.min + vec2(16.0, 10.0), g, Color32::WHITE);
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
    opened
}
