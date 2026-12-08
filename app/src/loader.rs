//! Pictures on demand: background threads decode thumbnails (system cache on Android) and
//! screen-size pictures into egui textures. The newest request goes first, and a request nobody
//! has asked for again in a few frames (scrolled past) is dropped, so fast scrolling stays quick.

use crate::media::Item;
use crate::plat;
use egui::{ColorImage, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// Grid cell.
    Thumb,
    /// Fits the screen (viewer, slideshow); a video's first frame.
    Screen,
    /// Larger, for zooming in (up to 4096 px).
    Big,
}

type Key = (i64, Kind);

struct Job {
    key: Key,
    item: Item,
    px: u32,
}

#[derive(Default)]
struct Queue {
    thumbs: Vec<Job>,
    fulls: Vec<Job>,
    /// Frame each queued key was last asked for.
    wanted: HashMap<Key, u64>,
    frame: u64,
    stop: bool,
    /// Being decoded right now.
    busy: HashSet<Key>,
}

pub enum Slot {
    Ready(TextureHandle),
    Failed,
}

pub struct Loader {
    ctx: egui::Context,
    q: Arc<(Mutex<Queue>, Condvar)>,
    rx: Receiver<(Key, Option<TextureHandle>)>,
    tex: HashMap<Key, (Slot, u64)>,
    pending: HashSet<Key>,
    frame: u64,
    /// Thumbnails kept in memory (more on big-memory devices).
    pub thumb_cap: usize,
    /// Edge in pixels thumbnails are asked for.
    pub thumb_px: u32,
    /// Longest side of screen pictures.
    pub screen_px: u32,
    /// When the first thumbnail arrived (test driver timing).
    pub first_thumb_at: Option<std::time::Instant>,
}

impl Loader {
    pub fn new(ctx: &egui::Context, threads: usize) -> Loader {
        let q = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let (tx, rx) = channel();
        // Thumbnail workers, plus one for screen-size pictures so the viewer never waits behind the grid.
        for n in 0..threads + 1 {
            let q = q.clone();
            let tx: Sender<(Key, Option<TextureHandle>)> = tx.clone();
            let ctx = ctx.clone();
            let full_worker = n == threads;
            std::thread::Builder::new()
                .name(format!("loader{n}"))
                .spawn(move || worker(q, tx, ctx, full_worker))
                .ok();
        }
        Loader {
            ctx: ctx.clone(),
            q,
            rx,
            tex: HashMap::new(),
            pending: HashSet::new(),
            frame: 0,
            thumb_cap: 500,
            thumb_px: 256,
            screen_px: 2048,
            first_thumb_at: None,
        }
    }

    /// Once per frame, before anything asks for pictures.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        while let Ok((key, t)) = self.rx.try_recv() {
            self.pending.remove(&key);
            if key.1 == Kind::Thumb && t.is_some() && self.first_thumb_at.is_none() {
                self.first_thumb_at = Some(std::time::Instant::now());
            }
            let slot = match t {
                Some(t) => Slot::Ready(t),
                None => Slot::Failed,
            };
            self.tex.insert(key, (slot, self.frame));
        }
        {
            let mut q = self.q.0.lock().unwrap();
            q.frame = self.frame;
            // Requests not renewed for 3 frames are dropped by the workers; forget them here too.
            let f = self.frame;
            let (wanted, busy) = (&q.wanted, &q.busy);
            self.pending.retain(|k| busy.contains(k) || wanted.get(k).is_some_and(|w| f - *w <= 3));
        }
        // Keep memory in check: thumbnails beyond the cap, screen pictures beyond 5, big beyond 1.
        for (kind, cap) in [(Kind::Thumb, self.thumb_cap), (Kind::Screen, 5), (Kind::Big, 1)] {
            let mut ks: Vec<(u64, Key)> =
                self.tex.iter().filter(|(k, _)| k.1 == kind).map(|(k, (_, used))| (*used, *k)).collect();
            if ks.len() > cap {
                ks.sort_unstable_by_key(|(u, _)| *u);
                for (_, k) in &ks[..ks.len() - cap] {
                    self.tex.remove(k);
                }
            }
        }
    }

    /// The picture if it's ready; otherwise asks for it (this frame).
    pub fn get(&mut self, item: &Item, kind: Kind) -> Option<&TextureHandle> {
        let key = (item.id, kind);
        if !self.tex.contains_key(&key) {
            self.request(item, kind);
            return None;
        }
        let (slot, used) = self.tex.get_mut(&key)?;
        *used = self.frame;
        match slot {
            Slot::Ready(t) => Some(t),
            Slot::Failed => None,
        }
    }

    pub fn failed(&self, id: i64, kind: Kind) -> bool {
        matches!(self.tex.get(&(id, kind)), Some((Slot::Failed, _)))
    }

    /// Asks for a picture without using it now (preloading the next one).
    pub fn request(&mut self, item: &Item, kind: Kind) {
        let key = (item.id, kind);
        if self.tex.contains_key(&key) {
            if let Some((_, used)) = self.tex.get_mut(&key) {
                *used = self.frame;
            }
            return;
        }
        let mut q = self.q.0.lock().unwrap();
        q.wanted.insert(key, self.frame);
        if self.pending.insert(key) {
            let px = match kind {
                Kind::Thumb => self.thumb_px,
                Kind::Screen => self.screen_px,
                Kind::Big => 4096,
            };
            let job = Job { key, item: item.clone(), px };
            if kind == Kind::Thumb { q.thumbs.push(job) } else { q.fulls.push(job) }
            self.q.1.notify_all();
        }
    }

    /// Forgets the pictures of one item (after rotating it).
    pub fn forget(&mut self, id: i64) {
        self.tex.retain(|k, _| k.0 != id);
        self.pending.retain(|k| k.0 != id);
    }

    pub fn forget_all(&mut self) {
        self.tex.clear();
        self.pending.clear();
    }

    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.q.0.lock().unwrap().stop = true;
        self.q.1.notify_all();
    }
}

fn worker(q: Arc<(Mutex<Queue>, Condvar)>, tx: Sender<(Key, Option<TextureHandle>)>, ctx: egui::Context, full: bool) {
    loop {
        let job = {
            let mut g = q.0.lock().unwrap();
            loop {
                if g.stop {
                    return;
                }
                let frame = g.frame;
                // Newest first; drop what wasn't asked for lately (scrolled past).
                let mut found = None;
                loop {
                    let next = if full { g.fulls.pop() } else { g.thumbs.pop() };
                    let Some(j) = next else { break };
                    let fresh = g.wanted.get(&j.key).is_some_and(|w| frame.saturating_sub(*w) <= 3);
                    if fresh {
                        found = Some(j);
                        break;
                    }
                    g.wanted.remove(&j.key);
                }
                if let Some(j) = found {
                    g.wanted.remove(&j.key);
                    g.busy.insert(j.key);
                    break j;
                }
                g = q.1.wait(g).unwrap();
            }
        };
        let px = match job.key.1 {
            Kind::Thumb => plat::thumb(&job.item, job.px),
            Kind::Screen | Kind::Big => plat::full(&job.item, job.px, job.px),
        };
        let tex = px.map(|p| {
            let img = ColorImage::from_rgba_unmultiplied([p.w, p.h], &p.rgba);
            let opts = TextureOptions { mipmap_mode: None, ..TextureOptions::LINEAR };
            ctx.load_texture(format!("m{}-{:?}", job.key.0, job.key.1), img, opts)
        });
        let sent = tx.send((job.key, tex));
        q.0.lock().unwrap().busy.remove(&job.key);
        if sent.is_err() {
            return;
        }
        ctx.request_repaint();
    }
}
