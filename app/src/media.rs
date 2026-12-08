//! The library: every photo and video, newest first, and the ways to group it (years, folders, all).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// MediaStore id on Android; a hash of the path on the desktop.
    pub id: i64,
    pub video: bool,
    pub path: String,
    /// When it was taken, local wall-clock time in ms since 1970.
    pub taken: i64,
    pub w: u32,
    pub h: u32,
    /// Degrees clockwise the stored picture must turn to be upright (MediaStore's ORIENTATION).
    pub orient: u16,
    pub dur_ms: u64,
    pub size: u64,
    pub mime: String,
}

impl Item {
    pub fn name(&self) -> &str {
        self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path)
    }
    pub fn folder(&self) -> &str {
        match self.path.rfind(['/', '\\']) {
            Some(i) => &self.path[..i],
            None => "",
        }
    }
    pub fn ym(&self) -> (i32, u32) {
        let (y, m, _) = civil(self.taken);
        (y, m)
    }
    /// Width and height as shown (after turning upright).
    pub fn shown_size(&self) -> (u32, u32) {
        if self.orient % 180 == 90 { (self.h, self.w) } else { (self.w, self.h) }
    }
}

/// Last part of a folder path ("/storage/emulated/0/DCIM/Camera" -> "Camera").
pub fn folder_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(path)
}

/// A folder path for people: without "/storage/emulated/0/".
pub fn nice_path(path: &str) -> String {
    for p in ["/storage/emulated/0/", "/sdcard/"] {
        if let Some(rest) = path.strip_prefix(p) {
            return rest.to_string();
        }
    }
    if let Some(rest) = path.strip_prefix("/storage/") {
        // SD card: "/storage/1234-ABCD/DCIM" -> "SD card/DCIM"
        if let Some((_, r)) = rest.split_once('/') {
            return format!("SD card/{r}");
        }
    }
    path.to_string()
}

/// (year, month 1-12, day) of a local ms time.
pub fn civil(ms: i64) -> (i32, u32, u32) {
    let days = ms.div_euclid(86_400_000);
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

pub const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// "3 March 2024, 14:05"
pub fn date_time(ms: i64) -> String {
    let (y, m, d) = civil(ms);
    let mins = ms.rem_euclid(86_400_000) / 60_000;
    format!("{d} {} {y}, {:02}:{:02}", MONTHS[m as usize - 1], mins / 60, mins % 60)
}

pub fn duration(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn bytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1e9 {
        format!("{:.2} GB", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1} MB", n / 1e6)
    } else {
        format!("{:.0} KB", (n / 1e3).max(1.0))
    }
}

/// Parses the index lines (Bridge.query / the cache): id, video, path, taken, w, h, orientation, duration, size, mime.
pub fn parse(text: &str) -> Vec<Item> {
    let mut out = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 10 {
            continue;
        }
        let n = |i: usize| f[i].parse::<i64>().unwrap_or(0);
        out.push(Item {
            id: n(0),
            video: f[1] == "1",
            path: f[2].to_string(),
            taken: n(3),
            w: n(4).max(0) as u32,
            h: n(5).max(0) as u32,
            orient: n(6).rem_euclid(360) as u16,
            dur_ms: n(7).max(0) as u64,
            size: n(8).max(0) as u64,
            mime: f[9].to_string(),
        });
    }
    sort(&mut out);
    out
}

pub fn to_text(items: &[Item]) -> String {
    let mut s = String::with_capacity(items.len() * 100);
    for i in items {
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            i.id, i.video as u8, i.path, i.taken, i.w, i.h, i.orient, i.dur_ms, i.size, i.mime
        ));
    }
    s
}

/// Newest first; same moment: by name.
pub fn sort(items: &mut [Item]) {
    items.sort_by(|a, b| b.taken.cmp(&a.taken).then_with(|| a.path.cmp(&b.path)));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Filter {
    #[default]
    Both,
    Photos,
    Videos,
}

impl Filter {
    pub fn keeps(self, i: &Item) -> bool {
        match self {
            Filter::Both => true,
            Filter::Photos => !i.video,
            Filter::Videos => i.video,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum View {
    #[default]
    Years,
    Folders,
    All,
}

impl View {
    pub fn label(self) -> &'static str {
        match self {
            View::Years => "Years",
            View::Folders => "Folders",
            View::All => "All",
        }
    }
    /// What swiping up / down in the viewer moves through.
    pub fn group_word(self) -> &'static str {
        match self {
            View::Years => "year",
            View::Folders => "folder",
            View::All => "month",
        }
    }
}

/// One year, one folder, or (All) one month: indices into the library, newest first.
#[derive(Clone, Debug)]
pub struct Group {
    pub key: String,
    pub title: String,
    pub sub: String,
    pub items: Vec<u32>,
}

pub fn groups(items: &[Item], view: View, filter: Filter) -> Vec<Group> {
    let kept = items.iter().enumerate().filter(|(_, i)| filter.keeps(i)).map(|(n, _)| n as u32);
    match view {
        View::Years => {
            let mut out: Vec<Group> = Vec::new();
            for n in kept {
                let y = items[n as usize].ym().0;
                match out.last_mut() {
                    Some(g) if g.key == y.to_string() => g.items.push(n),
                    _ => out.push(Group { key: y.to_string(), title: y.to_string(), sub: String::new(), items: vec![n] }),
                }
            }
            out
        }
        View::All => {
            let mut out: Vec<Group> = Vec::new();
            for n in kept {
                let (y, m) = items[n as usize].ym();
                let key = format!("{y}-{m:02}");
                match out.last_mut() {
                    Some(g) if g.key == key => g.items.push(n),
                    _ => out.push(Group { title: format!("{} {y}", MONTHS[m as usize - 1]), key, sub: String::new(), items: vec![n] }),
                }
            }
            out
        }
        View::Folders => {
            let mut map: std::collections::HashMap<&str, Vec<u32>> = std::collections::HashMap::new();
            for n in kept {
                map.entry(items[n as usize].folder()).or_default().push(n);
            }
            let mut out: Vec<Group> = map
                .into_iter()
                .map(|(f, v)| Group {
                    key: f.to_string(),
                    title: folder_name(f).to_string(),
                    sub: nice_path(f),
                    items: v,
                })
                .collect();
            // Most recently added to first (the newest item leads each list).
            out.sort_by(|a, b| {
                items[b.items[0] as usize].taken.cmp(&items[a.items[0] as usize].taken).then_with(|| a.key.cmp(&b.key))
            });
            out
        }
    }
}

/// Month sections of a list (newest first): (title, start, end) ranges into `list`.
pub fn months(items: &[Item], list: &[u32]) -> Vec<(String, usize, usize)> {
    let mut out: Vec<(String, usize, usize)> = Vec::new();
    let mut last = (i32::MIN, 0);
    for (k, &n) in list.iter().enumerate() {
        let ym = items[n as usize].ym();
        if ym != last {
            if let Some(s) = out.last_mut() {
                s.2 = k;
            }
            out.push((format!("{} {}", MONTHS[ym.1 as usize - 1], ym.0), k, list.len()));
            last = ym;
        }
    }
    out
}

pub const PHOTO_EXT: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "heif", "avif", "dng"];
pub const VIDEO_EXT: &[&str] = &["mp4", "mov", "m4v", "3gp", "mkv", "webm", "avi"];

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, path: &str, taken: i64, video: bool) -> Item {
        Item { id, video, path: path.into(), taken, w: 4, h: 3, orient: 0, dur_ms: 0, size: 1, mime: String::new() }
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(951_782_400_000), (2000, 2, 29));
        assert_eq!(civil(1_735_689_599_000), (2024, 12, 31));
        assert_eq!(civil(-1), (1969, 12, 31));
    }

    #[test]
    fn grouping() {
        let y24 = 1_710_000_000_000; // March 2024
        let y23 = 1_680_000_000_000; // March 2023
        let mut items = vec![
            item(1, "/s/DCIM/Camera/a.jpg", y23, false),
            item(2, "/s/DCIM/Camera/b.mp4", y24, true),
            item(3, "/s/Pictures/WhatsApp/c.jpg", y24 - 1000, false),
        ];
        sort(&mut items);
        let g = groups(&items, View::Years, Filter::Both);
        assert_eq!(g.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["2024", "2023"]);
        assert_eq!(g[0].items.len(), 2);
        let g = groups(&items, View::Folders, Filter::Photos);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].title, "WhatsApp");
        let g = groups(&items, View::All, Filter::Videos);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].title, "March 2024");
        let text = to_text(&items);
        assert_eq!(parse(&text), items);
    }

    #[test]
    fn paths() {
        assert_eq!(nice_path("/storage/emulated/0/DCIM/Camera"), "DCIM/Camera");
        assert_eq!(nice_path("/storage/1A2B-3C4D/DCIM"), "SD card/DCIM");
        assert_eq!(folder_name("/storage/emulated/0/DCIM/Camera"), "Camera");
    }
}
