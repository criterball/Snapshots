//! The few settings there are, saved as JSON in the app's data folder.

use crate::media::{Filter, View};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Order {
    #[default]
    Shuffle,
    NewestFirst,
    OldestFirst,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Fit {
    /// Fills the whole screen (edges of the photo may be cut off). No bars, no borders.
    #[default]
    Fill,
    /// Shows the whole photo (black at the sides when the shapes differ).
    Whole,
}

/// When the screen is kept from going to sleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Awake {
    /// The screen sleeps as usual, even during the photo frame.
    Never,
    /// While the photo frame runs or a video plays.
    #[default]
    Playing,
    /// Whenever Snapshots is on screen.
    Always,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Slideshow {
    /// Folders (full paths) the photo frame shows; empty = everything.
    pub folders: Vec<String>,
    pub seconds: u32,
    pub order: Order,
    pub fit: Fit,
    pub videos: bool,
    /// Start the photo frame as soon as Snapshots opens (for a tablet left on a charger).
    pub autostart: bool,
    /// Sleep timer: stop after this many minutes (0 = no timer), then close and turn the screen off.
    pub timer_min: u32,
    /// Stop at this time of day (minutes after midnight; -1 = not set).
    pub off_at: i32,
    /// A small clock in the corner.
    pub clock: bool,
}

impl Default for Slideshow {
    fn default() -> Self {
        Slideshow { folders: Vec::new(), seconds: 10, order: Order::Shuffle, fit: Fit::Fill, videos: false, autostart: false, timer_min: 0, off_at: -1, clock: false }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub view: View,
    pub filter: Filter,
    /// Grid cell size in points (pinch in the grid to change it).
    pub cell: f32,
    pub slideshow: Slideshow,
    pub awake: Awake,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { view: View::Years, filter: Filter::Both, cell: 0.0, slideshow: Slideshow::default(), awake: Awake::Playing }
    }
}

impl Settings {
    fn path() -> std::path::PathBuf {
        crate::plat::data_dir().join("settings.json")
    }
    pub fn load() -> Settings {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = Self::path().with_extension("tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, Self::path());
            }
        }
    }
}

pub const SECONDS: &[u32] = &[5, 10, 20, 30, 60, 120, 300];

pub fn seconds_label(s: u32) -> String {
    if s >= 60 { format!("{} min", s / 60) } else { format!("{s} s") }
}

/// Sleep timer choices in minutes (0 = off).
pub const TIMERS: &[u32] = &[0, 15, 30, 60, 90];

pub fn timer_label(m: u32) -> String {
    match m {
        0 => "Off".into(),
        60 => "1 hour".into(),
        90 => "1½ hours".into(),
        m => format!("{m} min"),
    }
}

/// "22:30" from minutes after midnight.
pub fn hhmm(min: i32) -> String {
    let m = min.rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}
