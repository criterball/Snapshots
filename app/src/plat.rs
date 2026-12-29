//! What the app needs from the system. Android: MediaStore, system thumbnails and file operations
//! through `Bridge.java` (JNI). Desktop (for development and screenshots): a folder walk and the
//! `image` crate.

use crate::media::Item;
use std::path::PathBuf;
use std::sync::OnceLock;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn set_data_dir(p: PathBuf) {
    let _ = std::fs::create_dir_all(&p);
    let _ = DATA_DIR.set(p);
}

/// Settings, the index cache and test output. Desktop: `SnapshotsData` beside the exe (portable).
pub fn data_dir() -> PathBuf {
    DATA_DIR
        .get_or_init(|| {
            let base = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())).unwrap_or_default();
            let p = base.join("SnapshotsData");
            let _ = std::fs::create_dir_all(&p);
            p
        })
        .clone()
}

/// Decoded pixels.
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

impl Pixels {
    fn from_bridge(b: Vec<u8>) -> Option<Pixels> {
        if b.len() < 8 {
            return None;
        }
        let w = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
        let h = u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as usize;
        if w == 0 || h == 0 || b.len() < 8 + w * h * 4 {
            return None;
        }
        let mut rgba = b;
        rgba.drain(..8);
        rgba.truncate(w * h * 4);
        Some(Pixels { w, h, rgba })
    }
}

/// Folder new copies / moves can go to by default (a "New folder" is made here).
pub fn pictures_root() -> String {
    #[cfg(target_os = "android")]
    {
        "/storage/emulated/0/Pictures".into()
    }
    #[cfg(not(target_os = "android"))]
    {
        desktop::root().to_string_lossy().into_owned()
    }
}

// ============================================================================ Android

#[cfg(target_os = "android")]
pub use android::*;

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
    use jni::{JNIEnv, JavaVM};

    static JVM: OnceLock<JavaVM> = OnceLock::new();
    static BRIDGE: OnceLock<GlobalRef> = OnceLock::new();
    static VIDEO: OnceLock<GlobalRef> = OnceLock::new();

    /// Called once from `android_main`: finds Bridge (through the activity's class loader, the
    /// only one that knows the APK's classes) and hands it the activity.
    pub fn init(vm: *mut std::ffi::c_void, activity: *mut std::ffi::c_void) -> Result<(), String> {
        let vm = unsafe { JavaVM::from_raw(vm as *mut jni::sys::JavaVM) }.map_err(|e| e.to_string())?;
        let mut env = vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
        let act = unsafe { JObject::from_raw(activity as jni::sys::jobject) };
        let load = |env: &mut JNIEnv, name: &str| -> jni::errors::Result<GlobalRef> {
            let loader = env.call_method(&act, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
            let n = env.new_string(name)?;
            let c = env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&n)])?.l()?;
            env.new_global_ref(c)
        };
        let r = (|| -> jni::errors::Result<()> {
            let b = load(&mut env, "app.snapshots.Bridge")?;
            let v = load(&mut env, "app.snapshots.Bridge$Video")?;
            let cls: &JClass = b.as_obj().into();
            env.call_static_method(cls, "init", "(Landroid/app/Activity;)V", &[JValue::Object(&act)])?;
            let _ = BRIDGE.set(b);
            let _ = VIDEO.set(v);
            Ok(())
        })();
        if r.is_err() && env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        drop(env);
        let _ = JVM.set(vm);
        r.map_err(|e| e.to_string())
    }

    /// Runs `f` with a JNI env on this thread, inside a local frame (no leaked local references on
    /// long-lived threads). Java exceptions are cleared and give None.
    pub fn with_env<R>(f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<R>) -> Option<R> {
        let vm = JVM.get()?;
        let mut env = vm.attach_current_thread_permanently().ok()?;
        let r = env.with_local_frame(32, |env| f(env));
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        r.ok()
    }

    pub fn bridge() -> Option<&'static JClass<'static>> {
        BRIDGE.get().map(|g| <&JClass>::from(g.as_obj()))
    }
    pub fn video_class() -> Option<&'static JClass<'static>> {
        VIDEO.get().map(|g| <&JClass>::from(g.as_obj()))
    }

    fn call_bool(name: &str) -> bool {
        with_env(|env| env.call_static_method(bridge().unwrap(), name, "()Z", &[])?.z()).unwrap_or(false)
    }

    fn call_bytes(name: &str, sig: &str, args: &[JValue]) -> Option<Vec<u8>> {
        with_env(|env| {
            let o = env.call_static_method(bridge().unwrap(), name, sig, args)?.l()?;
            if o.is_null() {
                return Ok(None);
            }
            let a = JByteArray::from(o);
            Ok(Some(env.convert_byte_array(&a)?))
        })
        .flatten()
    }

    fn call_string(name: &str, sig: &str, strings: &[&str]) -> String {
        with_env(|env| {
            let mut objs: Vec<JObject> = Vec::new();
            for s in strings {
                objs.push(env.new_string(s)?.into());
            }
            let args: Vec<JValue> = objs.iter().map(JValue::Object).collect();
            let o = env.call_static_method(bridge().unwrap(), name, sig, &args)?.l()?;
            let s = JString::from(o);
            Ok(env.get_string(&s)?.into())
        })
        .unwrap_or_else(|| "The system refused".into())
    }

    pub fn has_access() -> bool {
        call_bool("hasAccess")
    }
    pub fn ask_access() {
        with_env(|env| env.call_static_method(bridge().unwrap(), "askAccess", "()V", &[]).map(|_| ()));
    }

    pub fn scan() -> Result<Vec<Item>, String> {
        let text = with_env(|env| {
            let o = env.call_static_method(bridge().unwrap(), "query", "()Ljava/lang/String;", &[])?.l()?;
            let s = JString::from(o);
            Ok(String::from(env.get_string(&s)?))
        })
        .ok_or("MediaStore query failed")?;
        if let Some(e) = text.strip_prefix("ERROR\t") {
            return Err(e.to_string());
        }
        Ok(crate::media::parse(&text))
    }

    pub fn thumb(item: &Item, size: u32) -> Option<Pixels> {
        let b = call_bytes("thumb", "(JZI)[B", &[JValue::Long(item.id), JValue::Bool(item.video as u8), JValue::Int(size as i32)])?;
        Pixels::from_bridge(b)
    }

    pub fn full(item: &Item, max_w: u32, max_h: u32) -> Option<Pixels> {
        let b = with_env(|env| {
            let p = env.new_string(&item.path)?;
            let o = env
                .call_static_method(
                    bridge().unwrap(),
                    "full",
                    "(Ljava/lang/String;ZII)[B",
                    &[JValue::Object(&p), JValue::Bool(item.video as u8), JValue::Int(max_w as i32), JValue::Int(max_h as i32)],
                )?
                .l()?;
            if o.is_null() {
                return Ok(None);
            }
            Ok(Some(env.convert_byte_array(&JByteArray::from(o))?))
        })
        .flatten()?;
        Pixels::from_bridge(b)
    }

    pub fn delete(item: &Item) -> Result<(), String> {
        let r = with_env(|env| {
            let p = env.new_string(&item.path)?;
            let o = env
                .call_static_method(
                    bridge().unwrap(),
                    "delete",
                    "(JZLjava/lang/String;)Ljava/lang/String;",
                    &[JValue::Long(item.id), JValue::Bool(item.video as u8), JValue::Object(&p)],
                )?
                .l()?;
            Ok(String::from(env.get_string(&JString::from(o))?))
        })
        .unwrap_or_else(|| "The system refused".into());
        if r.is_empty() { Ok(()) } else { Err(r) }
    }

    fn ok(s: String) -> Result<(), String> {
        if s.is_empty() { Ok(()) } else { Err(s) }
    }

    pub fn move_file(from: &str, to: &str) -> Result<(), String> {
        ok(call_string("move", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", &[from, to]))
    }
    pub fn copy_file(from: &str, to: &str) -> Result<(), String> {
        ok(call_string("copy", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", &[from, to]))
    }
    pub fn make_dir(path: &str) -> Result<(), String> {
        ok(call_string("mkdir", "(Ljava/lang/String;)Ljava/lang/String;", &[path]))
    }

    pub fn rotate(item: &Item, clockwise: bool) -> Result<(), String> {
        let r = with_env(|env| {
            let p = env.new_string(&item.path)?;
            let o = env
                .call_static_method(
                    bridge().unwrap(),
                    "rotate",
                    "(Ljava/lang/String;Z)Ljava/lang/String;",
                    &[JValue::Object(&p), JValue::Bool(clockwise as u8)],
                )?
                .l()?;
            Ok(String::from(env.get_string(&JString::from(o))?))
        })
        .unwrap_or_else(|| "The system refused".into());
        ok(r)
    }

    /// Crops `item` to `r` (0..1 of the upright picture: left, top, right, bottom) into `dst`
    /// (`dst == item.path` replaces the original).
    pub fn crop(item: &Item, dst: &str, r: [f32; 4]) -> Result<(), String> {
        let res = with_env(|env| {
            let a = env.new_string(&item.path)?;
            let b = env.new_string(dst)?;
            let o = env
                .call_static_method(
                    bridge().unwrap(),
                    "crop",
                    "(Ljava/lang/String;Ljava/lang/String;FFFF)Ljava/lang/String;",
                    &[JValue::Object(&a), JValue::Object(&b), JValue::Float(r[0]), JValue::Float(r[1]), JValue::Float(r[2]), JValue::Float(r[3])],
                )?
                .l()?;
            Ok(String::from(env.get_string(&JString::from(o))?))
        })
        .unwrap_or_else(|| "The system refused".into());
        ok(res)
    }

    /// Changes the colours of `item` by a matrix (adjust.rs) into `dst` (`dst == item.path`
    /// replaces the original).
    pub fn adjust(item: &Item, dst: &str, m: crate::adjust::Matrix) -> Result<(), String> {
        let res = with_env(|env| {
            let a = env.new_string(&item.path)?;
            let b = env.new_string(dst)?;
            let f = env.new_float_array(m.len() as i32)?;
            env.set_float_array_region(&f, 0, &m)?;
            let o = env
                .call_static_method(
                    bridge().unwrap(),
                    "adjust",
                    "(Ljava/lang/String;Ljava/lang/String;[F)Ljava/lang/String;",
                    &[JValue::Object(&a), JValue::Object(&b), JValue::Object(&f)],
                )?
                .l()?;
            Ok(String::from(env.get_string(&JString::from(o))?))
        })
        .unwrap_or_else(|| "The system refused".into());
        ok(res)
    }

    /// Closes the window and removes the task (before the process exits).
    pub fn close_window() {
        with_env(|env| {
            env.call_static_method(bridge().unwrap(), "closeWindow", "()V", &[])?;
            Ok(())
        });
    }

    pub fn share(items: &[&Item]) {
        with_env(|env| {
            let ids: Vec<i64> = items.iter().map(|i| i.id).collect();
            let vids: Vec<u8> = items.iter().map(|i| i.video as u8).collect();
            let a = env.new_long_array(ids.len() as i32)?;
            env.set_long_array_region(&a, 0, &ids)?;
            let b = env.new_boolean_array(vids.len() as i32)?;
            env.set_boolean_array_region(&b, 0, &vids)?;
            env.call_static_method(bridge().unwrap(), "share", "([J[Z)V", &[JValue::Object(&a), JValue::Object(&b)])?;
            Ok(())
        });
    }

    pub fn keep_screen_on(on: bool) {
        with_env(|env| env.call_static_method(bridge().unwrap(), "keepScreenOn", "(Z)V", &[JValue::Bool(on as u8)]).map(|_| ()));
    }
    pub fn full_screen(on: bool) {
        with_env(|env| env.call_static_method(bridge().unwrap(), "fullScreen", "(Z)V", &[JValue::Bool(on as u8)]).map(|_| ()));
    }
    /// Test driver: above the lock screen, screen kept on (see Bridge.testOnTop).
    pub fn test_on_top(on: bool) {
        with_env(|env| env.call_static_method(bridge().unwrap(), "testOnTop", "(Z)V", &[JValue::Bool(on as u8)]).map(|_| ()));
    }
    /// How many times the app came back to the front (Main.onResume); changes mean "check again".
    pub fn resume_count() -> i32 {
        with_env(|env| env.get_static_field(bridge().unwrap(), "resumes", "I")?.i()).unwrap_or(0)
    }
    /// Local wall-clock time in ms.
    pub fn local_now_ms() -> i64 {
        with_env(|env| env.call_static_method(bridge().unwrap(), "localNow", "()J", &[])?.j()).unwrap_or(0)
    }
    pub fn set_wallpaper(item: &Item) {
        with_env(|env| env.call_static_method(bridge().unwrap(), "setWallpaper", "(J)V", &[JValue::Long(item.id)]).map(|_| ()));
    }
    /// The user allowed Snapshots to turn the screen off (screen lock permission).
    pub fn can_lock() -> bool {
        with_env(|env| env.call_static_method(bridge().unwrap(), "canLock", "()Z", &[])?.z()).unwrap_or(false)
    }
    pub fn ask_lock() {
        with_env(|env| env.call_static_method(bridge().unwrap(), "askLock", "()V", &[]).map(|_| ()));
    }
    pub fn remove_lock() {
        with_env(|env| env.call_static_method(bridge().unwrap(), "removeLock", "()V", &[]).map(|_| ()));
    }
    /// Turns the screen off (if allowed); false if not allowed.
    pub fn lock_now() -> bool {
        with_env(|env| env.call_static_method(bridge().unwrap(), "lockNow", "()Z", &[])?.z()).unwrap_or(false)
    }
}

// ============================================================================ Desktop

#[cfg(not(target_os = "android"))]
pub use desktop::*;

#[cfg(not(target_os = "android"))]
mod desktop {
    use super::*;
    use crate::media::{PHOTO_EXT, VIDEO_EXT};
    use std::path::Path;

    static ROOT: OnceLock<PathBuf> = OnceLock::new();

    /// The folder shown on the desktop: `--root <dir>`, else the user's Pictures folder.
    pub fn set_root(p: PathBuf) {
        let _ = ROOT.set(p);
    }
    pub fn root() -> PathBuf {
        ROOT.get_or_init(|| {
            let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
            home.join("Pictures")
        })
        .clone()
    }

    pub fn has_access() -> bool {
        true
    }
    pub fn ask_access() {}
    pub fn keep_screen_on(_: bool) {}
    pub fn test_on_top(_: bool) {}
    pub fn full_screen(_: bool) {}
    pub fn resume_count() -> i32 {
        0
    }
    pub fn share(_: &[&Item]) {}
    pub fn local_now_ms() -> i64 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        now + local_offset_ms()
    }
    pub fn set_wallpaper(_: &Item) {}
    pub fn can_lock() -> bool {
        false
    }
    pub fn ask_lock() {}
    pub fn remove_lock() {}
    pub fn lock_now() -> bool {
        false
    }

    fn id_of(p: &str) -> i64 {
        // FNV-1a: stable between runs.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in p.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        (h >> 1) as i64
    }

    fn local_offset_ms() -> i64 {
        time::UtcOffset::current_local_offset().map(|o| o.whole_seconds() as i64 * 1000).unwrap_or(0)
    }

    pub fn scan() -> Result<Vec<Item>, String> {
        let off = local_offset_ms();
        let mut out = Vec::new();
        let mut stack = vec![root()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(md) = e.metadata() else { continue };
                if md.is_dir() {
                    if !p.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(true) {
                        stack.push(p);
                    }
                    continue;
                }
                let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                let video = VIDEO_EXT.contains(&ext.as_str());
                if !video && !PHOTO_EXT.contains(&ext.as_str()) {
                    continue;
                }
                let path = p.to_string_lossy().replace('\\', "/");
                let modified = md
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                let (w, h) = if video { (0, 0) } else { image::image_dimensions(&p).unwrap_or((0, 0)) };
                out.push(Item {
                    id: id_of(&path),
                    video,
                    path,
                    taken: modified + off,
                    w,
                    h,
                    orient: 0,
                    dur_ms: 0,
                    size: md.len(),
                    mime: if video { format!("video/{ext}") } else { format!("image/{ext}") },
                });
            }
        }
        crate::media::sort(&mut out);
        Ok(out)
    }

    fn decode(path: &str, max: u32) -> Option<Pixels> {
        let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
        let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
        let rgba = img.to_rgba8();
        Some(Pixels { w: rgba.width() as usize, h: rgba.height() as usize, rgba: rgba.into_raw() })
    }

    pub fn thumb(item: &Item, size: u32) -> Option<Pixels> {
        if item.video {
            return None;
        }
        decode(&item.path, size)
    }

    pub fn full(item: &Item, max_w: u32, max_h: u32) -> Option<Pixels> {
        if item.video {
            return None;
        }
        decode(&item.path, max_w.max(max_h))
    }

    pub fn delete(item: &Item) -> Result<(), String> {
        std::fs::remove_file(&item.path).map_err(|e| e.to_string())
    }
    pub fn move_file(from: &str, to: &str) -> Result<(), String> {
        if Path::new(to).exists() {
            return Err("Already there".into());
        }
        if let Some(d) = Path::new(to).parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::rename(from, to).or_else(|_| std::fs::copy(from, to).and_then(|_| std::fs::remove_file(from))).map_err(|e| e.to_string())
    }
    pub fn copy_file(from: &str, to: &str) -> Result<(), String> {
        if Path::new(to).exists() {
            return Err("Already there".into());
        }
        if let Some(d) = Path::new(to).parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::copy(from, to).map(|_| ()).map_err(|e| e.to_string())
    }
    pub fn make_dir(path: &str) -> Result<(), String> {
        std::fs::create_dir_all(path).map_err(|e| e.to_string())
    }
    pub fn rotate(_: &Item, _: bool) -> Result<(), String> {
        Err("Rotating is done on Android only".into())
    }
    /// Desktop (development and the test driver): same rules as Android, without the tags.
    pub fn crop(item: &Item, dst: &str, r: [f32; 4]) -> Result<(), String> {
        let replace = dst == item.path;
        if !replace && Path::new(dst).exists() {
            return Err("Already there".into());
        }
        let img = image::ImageReader::open(&item.path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?.decode().map_err(|e| e.to_string())?;
        let (w, h) = (img.width() as f32, img.height() as f32);
        let x0 = (r[0] * w).round().clamp(0.0, w) as u32;
        let y0 = (r[1] * h).round().clamp(0.0, h) as u32;
        let x1 = (r[2] * w).round().clamp(0.0, w) as u32;
        let y1 = (r[3] * h).round().clamp(0.0, h) as u32;
        if x1 < x0 + 2 || y1 < y0 + 2 {
            return Err("The cropped part is too small".into());
        }
        write(img.crop_imm(x0, y0, x1 - x0, y1 - y0), dst, replace)
    }
    pub fn adjust(item: &Item, dst: &str, m: crate::adjust::Matrix) -> Result<(), String> {
        let replace = dst == item.path;
        if !replace && Path::new(dst).exists() {
            return Err("Already there".into());
        }
        let img = image::ImageReader::open(&item.path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?.decode().map_err(|e| e.to_string())?;
        let mut px = img.to_rgba8();
        crate::adjust::apply(&m, &mut px);
        write(px.into(), dst, replace)
    }
    fn write(out: image::DynamicImage, dst: &str, replace: bool) -> Result<(), String> {
        let ext = Path::new(dst).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let tmp = if replace { format!("{dst}.changing.{ext}") } else { dst.to_string() };
        let res = if ext == "jpg" || ext == "jpeg" { out.to_rgb8().save(&tmp) } else { out.save(&tmp) };
        if let Err(e) = res {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.to_string());
        }
        if replace {
            std::fs::rename(&tmp, dst).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                e.to_string()
            })?;
        }
        Ok(())
    }
}
