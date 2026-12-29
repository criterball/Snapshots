//! File-operation self-test (Android): works only inside Pictures/SnapshotsTest and
//! Pictures/SnapshotsTest2, which it cleans up afterwards. Runs the same calls the buttons use
//! (plat::move_file / copy_file / rotate / delete, ops::free_path) and checks each result both on
//! disk and in MediaStore. Started with `--selftest fileops`; the report goes to shots/fileops.txt.

use crate::media::Item;
use crate::{ops, plat};
use std::path::Path;

const DIR: &str = "/storage/emulated/0/Pictures/SnapshotsTest";
const DIR2: &str = "/storage/emulated/0/Pictures/SnapshotsTest2";

struct Report {
    lines: Vec<String>,
    failed: usize,
}

impl Report {
    fn check(&mut self, what: &str, ok: bool, detail: String) {
        if !ok {
            self.failed += 1;
        }
        self.lines.push(format!("{} {what}{}", if ok { "PASS" } else { "FAIL" }, if detail.is_empty() { String::new() } else { format!(" ({detail})") }));
    }
}

fn lib() -> Vec<Item> {
    plat::scan().unwrap_or_default()
}

fn find<'a>(l: &'a [Item], path: &str) -> Option<&'a Item> {
    l.iter().find(|i| i.path == path)
}

#[cfg(target_os = "android")]
fn tell_mediastore(path: &str) {
    plat::with_env(|env| {
        let p = env.new_string(path)?;
        env.call_static_method(plat::bridge().unwrap(), "scanPath", "(Ljava/lang/String;)V", &[jni::objects::JValue::Object(&p)])?;
        Ok(())
    });
}
#[cfg(not(target_os = "android"))]
fn tell_mediastore(_: &str) {}

pub fn fileops() -> String {
    let mut r = Report { lines: Vec::new(), failed: 0 };
    let t = |n: u32| format!("{DIR}/t{n}.jpg");
    // 0. The pushed test pictures, known to MediaStore.
    for n in 1..=6 {
        tell_mediastore(&t(n));
    }
    let l = lib();
    let found = (1..=6).filter(|&n| find(&l, &t(n)).is_some()).count();
    r.check("6 test pictures found in the library", found == 6, format!("{found} found"));
    if found < 6 {
        return finish(r);
    }
    let item = |l: &[Item], n: u32| find(l, &t(n)).cloned().unwrap();

    // 1. Rename (same folder).
    let to = format!("{DIR}/renamed one.jpg");
    let res = plat::move_file(&t(1), &to);
    let l = lib();
    r.check(
        "rename t1.jpg -> 'renamed one.jpg'",
        res.is_ok() && Path::new(&to).exists() && !Path::new(&t(1)).exists() && find(&l, &to).is_some() && find(&l, &t(1)).is_none(),
        format!("{res:?}"),
    );

    // 2. Copy to a new folder (made on the way).
    let c2 = ops::free_path(DIR2, "t2.jpg");
    let res = plat::copy_file(&t(2), &c2);
    let l = lib();
    let same_size = std::fs::metadata(&t(2)).map(|m| m.len()).ok() == std::fs::metadata(&c2).map(|m| m.len()).ok();
    r.check(
        "copy t2.jpg into SnapshotsTest2 (new folder)",
        res.is_ok() && Path::new(&t(2)).exists() && Path::new(&c2).exists() && same_size && find(&l, &c2).is_some() && find(&l, &t(2)).is_some(),
        format!("{res:?}"),
    );

    // 3. Move to that folder.
    let m3 = ops::free_path(DIR2, "t3.jpg");
    let res = plat::move_file(&t(3), &m3);
    let l = lib();
    r.check(
        "move t3.jpg into SnapshotsTest2",
        res.is_ok() && Path::new(&m3).exists() && !Path::new(&t(3)).exists() && find(&l, &m3).is_some() && find(&l, &t(3)).is_none(),
        format!("{res:?}"),
    );

    // 4. Rotate (orientation tag only): MediaStore should then say 90 degrees.
    let it = item(&l, 4);
    let before = std::fs::metadata(&t(4)).map(|m| m.len()).unwrap_or(0);
    let res = plat::rotate(&it, true);
    let l = lib();
    let o = find(&l, &t(4)).map(|i| i.orient);
    r.check("rotate t4.jpg a quarter turn", res.is_ok() && o == Some(90), format!("{res:?}, orientation now {o:?}, size {before} -> {}", std::fs::metadata(&t(4)).map(|m| m.len()).unwrap_or(0)));
    let res = plat::rotate(find(&l, &t(4)).unwrap_or(&it), true);
    let l = lib();
    let o = find(&l, &t(4)).map(|i| i.orient);
    r.check("rotate t4.jpg again (180)", res.is_ok() && o == Some(180), format!("{res:?}, orientation now {o:?}"));

    // 5. Delete (permanent).
    let it = item(&l, 5);
    let res = plat::delete(&it);
    let l = lib();
    r.check(
        "delete t5.jpg (permanent)",
        res.is_ok() && !Path::new(&t(5)).exists() && find(&l, &t(5)).is_none(),
        format!("{res:?}"),
    );

    // 6. Copy into the same folder: a free name "t6 (1).jpg", the original untouched.
    let c6 = ops::free_path(DIR, "t6.jpg");
    let res = plat::copy_file(&t(6), &c6);
    r.check(
        "copy t6.jpg beside itself -> 't6 (1).jpg'",
        res.is_ok() && c6.ends_with("t6 (1).jpg") && Path::new(&c6).exists() && Path::new(&t(6)).exists(),
        format!("{res:?} -> {c6}"),
    );

    // 7. Refuses to overwrite.
    let res = plat::move_file(&t(6), &c6);
    r.check("moving onto an existing name is refused", res.is_err() && Path::new(&t(6)).exists(), format!("{res:?}"));

    // 8-10. Crop (left 10%, top 20%, right 30%, bottom 10% off), checked on the pixels as shown.
    let cut = [0.1, 0.2, 0.7, 0.9];
    let near = |p: &plat::Pixels, x: usize, y: usize, want: [u8; 3]| -> (bool, [u8; 3]) {
        let i = (y.min(p.h - 1) * p.w + x.min(p.w - 1)) * 4;
        let got = [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]];
        (got.iter().zip(want).all(|(a, b)| (*a as i32 - b as i32).abs() < 40), got)
    };
    let white = [255, 255, 255];
    let black = [0, 0, 0];
    let turned_over = crate::adjust::Look { negative: true, ..Default::default() }.matrix();
    let mut change_check = |r: &mut Report, negative: bool, what: &str, orig: Option<Item>, replace: bool, size: (u32, u32), orient: u16, probes: &[(usize, usize, [u8; 3])]| {
        let Some(orig) = orig else {
            r.check(what, false, "test picture missing".into());
            return;
        };
        let before = std::fs::metadata(&orig.path).map(|m| m.len()).unwrap_or(0);
        let dst = if replace { orig.path.clone() } else { ops::copy_path(&orig, if negative { "adjusted" } else { "cropped" }) };
        let res = if negative { plat::adjust(&orig, &dst, turned_over) } else { plat::crop(&orig, &dst, cut) };
        let l = lib();
        let got = find(&l, &dst).cloned();
        let orig_ok = replace || std::fs::metadata(&orig.path).map(|m| m.len()).unwrap_or(0) == before;
        let Some(it) = got else {
            r.check(what, false, format!("{res:?}, {dst} not in the library"));
            return;
        };
        let pix = plat::full(&it, 4000, 4000);
        let mut bad = Vec::new();
        if let Some(p) = &pix {
            for &(x, y, want) in probes {
                let (ok, g) = near(p, x, y, want);
                if !ok {
                    bad.push(format!("({x},{y}) {g:?} not {want:?}"));
                }
            }
        }
        let ok = res.is_ok()
            && orig_ok
            && it.shown_size() == size
            && it.orient == orient
            && pix.as_ref().is_some_and(|p| (p.w as u32, p.h as u32) == size)
            && bad.is_empty()
            && (it.taken - orig.taken).abs() < 2000
            && (!replace || it.id == orig.id);
        r.check(
            what,
            ok,
            format!(
                "{res:?} -> {} {:?} orient {} pixels {:?}, taken {} vs {}, {}",
                media_name(&dst),
                it.shown_size(),
                it.orient,
                pix.as_ref().map(|p| (p.w, p.h)),
                it.taken,
                orig.taken,
                if bad.is_empty() { "colours right".to_string() } else { bad.join("; ") }
            ),
        );
    };
    // t2 upright, 1200 x 800, 2 white bars (x < 200 below the dark top). Kept: x 120..840, y 160..720.
    let l = lib();
    change_check(&mut r, false, "crop t2.jpg as a new copy", find(&l, &t(2)).cloned(), false, (720, 560), 0, &[(40, 300, white), (400, 300, [60, 160, 80])]);
    // t4 turned 180 by the rotate test: the stored picture's dark top is at the bottom as shown.
    change_check(&mut r, false, "crop t4.jpg (turned 180) over the original", find(&l, &t(4)).cloned(), true, (720, 560), 180, &[(700, 100, white), (100, 100, [220, 170, 40]), (100, 548, [20, 20, 20])]);
    // t6 turned a quarter: shown 800 x 1200; kept x 80..560, y 240..1080 -> top part white, below teal.
    let res = plat::rotate(&item(&l, 6), true);
    let l = lib();
    r.check("rotate t6.jpg a quarter turn (for the crop)", res.is_ok(), format!("{res:?}"));
    change_check(&mut r, false, "crop t6.jpg (turned 90) as a new copy", find(&l, &t(6)).cloned(), false, (480, 840), 90, &[(240, 100, white), (240, 700, [40, 170, 170]), (470, 700, [40, 170, 170])]);
    // 11-12. Colours: a negative as a new copy, and of a turned photo over the original.
    let l = lib();
    change_check(&mut r, true, "negative of t2.jpg as a new copy", find(&l, &t(2)).cloned(), false, (1200, 800), 0, &[(40, 300, black), (400, 300, [195, 95, 175]), (600, 40, [235, 235, 235])]);
    change_check(&mut r, true, "negative of t6.jpg (turned 90) over the original", find(&l, &t(6)).cloned(), true, (800, 1200), 90, &[(320, 340, black), (320, 940, [215, 85, 85])]);

    // Clean up: delete everything the test made, then the folders.
    let l = lib();
    let mine: Vec<Item> = l.iter().filter(|i| i.path.starts_with(&format!("{DIR}/")) || i.path.starts_with(&format!("{DIR2}/"))).cloned().collect();
    for i in &mine {
        let _ = plat::delete(i);
    }
    let _ = std::fs::remove_dir(DIR2);
    let _ = std::fs::remove_dir(DIR);
    let l = lib();
    let left = l.iter().filter(|i| i.path.starts_with(DIR)).count();
    r.check("clean-up: test folders and library entries gone", left == 0 && !Path::new(DIR).exists() && !Path::new(DIR2).exists(), format!("{left} left"));
    finish(r)
}

fn finish(r: Report) -> String {
    let mut s = r.lines.join("\n");
    s.push_str(&format!("\n{}\n", if r.failed == 0 { "ALL PASSED".to_string() } else { format!("{} FAILED", r.failed) }));
    s
}

fn media_name(p: &str) -> &str {
    crate::media::folder_name(p)
}
