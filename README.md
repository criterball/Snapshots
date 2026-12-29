# Snapshots

> **Experimental.** I made this because I needed something simple for my own phone and tablets.
> If you choose to use it, you take the responsibility if it blows up in your face.
> Note: deleting a photo or video in Snapshots is **permanent** (there is no bin and no undo).

A quick photo and video viewer for Android, written in Rust (egui) with a small Java bridge.

- Years, Folders and Timeline views; Photos / Videos / Both filter; pinch the grid to resize;
  a fast-scroll handle to fly through the years.
- Viewer: swipe left/right for next/previous, up/down for next/previous folder (or year / month);
  pinch or double-tap to zoom; pinch in at normal size to go back to the folder / year / Timeline;
  videos start straight away (hardware decoding).
- Photo frame: choose folders, interval and order; fills the screen with no frames or borders;
  optional clock; sleep timer (15 / 30 / 60 / 90 min) or a turn-off time, after which Snapshots
  closes and (if you allow it once) turns the screen off.
- Keep-the-screen-awake setting: never / during photo frame and videos / always.
- Tools: crop, and adjust colours (brightness, contrast, saturation, warmth, black & white, negative),
  saved as a new copy or over the original.
- Tap the Back button three times quickly to close Snapshots.
- Basics: rotate (lossless, EXIF), rename, copy, move, share, set as wallpaper, info, delete.
- Landscape tablet layout (tabs down the side).
- No internet permission: nothing leaves the device.

## Install

Download `Snapshots-0.1.3-arm64.apk` from Releases (arm64, Android 10 or newer). On first start, tap
"Allow access" and switch on "Allow access to manage all files" (Android 11+).

If you allowed "turn the screen off" (Android device admin, screen lock only), remove it in
Settings before uninstalling: Android asks for that first.

## Build

Windows + Git Bash, Rust with the aarch64-linux-android target, Android SDK/NDK and a JDK;
see `scripts/env.sh`, `scripts/env_android.sh` (paths are for my machine) and
`scripts/build_apk.sh` (cargo -> javac + d8 -> aapt2 -> zipalign -> apksigner, no Gradle).
You need your own signing key in `keys/`.

## Licence

GPL-3.0 (see `LICENSE`). Anyone who distributes a changed version must publish its source under
GPL-3.0 too. No warranty of any kind.

Built with Claude (Anthropic).
