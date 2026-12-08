# Snapshots — status

## v0.1.0 (2026-12-08) — built and tested on the Idea Tab Pro (TB373FU, Android 16)
- APK: dist/Snapshots-0.1.0-arm64.apk (3.8 MB, arm64, minSdk 29, no INTERNET permission).
- Measured on the tablet (5,070 items: 4,811 photos, 259 videos):
  library read 266-297 ms, first thumbnails 300 ms after start (47 ms when warm),
  video first frame 108 ms (a 2-hour MKV).
- Test driver: 22 screens + back_test; real adb swipes (left = next, up = next year) and Back key verified.

## 2026-12-08 later
- Keep the screen awake setting (user request): Never / During photo frame and videos (default) /
  Always while Snapshots is open. One place in lib.rs applies it. Settings screen checked on the tablet;
  the screen-on flag itself during a long run is not yet measured.

## 2026-12-08 evening
- Goal 3 done: file-operation self-test (`scripts/fileops_test.sh`, made-up pictures in
  Pictures/SnapshotsTest only, cleaned up) ALL PASSED on Idea Tab Pro (Android 16) and TB-X606F (Android 10).
  Fixed: double rotate within one second kept the old orientation in MediaStore (mtime now bumped);
  Android 10 scanner deadlock in the test path; app restarting after test exit (closeWindow first).
- Built, NOT yet tested beyond a no-crash run (resume here):
  photo frame sleep timer + "turn off at" + clock (show.rs), screen off via device admin (Admin.java,
  force-lock only; `adb shell dpm set-active-admin app.snapshots/.Admin` for tests; remove via Settings),
  set as wallpaper (viewer ⋮), fast-scroll handle (grid.rs media_grid), landscape rail (grid::is_wide).
  To test: landscape via `settings put system user_rotation 1` (restore afterwards), timer power-off on X606F.
- Moto g86: user will test it later (can't be connected).
- GitHub: criterball/Snapshots (public, user asked 2026-12-08) + release v0.1.0 with the APK.

## How to build / test
- `bash scripts/build_apk.sh --install` (cargo -> javac+d8 -> aapt2 -> sign; copies APK to dist/).
- `bash scripts/tablet_test.sh <prefix> [steps]` -> temp/snap_shots/<prefix>/ (screens + metrics.txt).
  Sets media volume 0 first (`cmd audio set-volume 3 0`; restore to the old value afterwards) and the
  app mutes all video in test mode. Test mode shows the app above the PIN lock screen (device stays locked).
- Desktop dev build: `cargo run -p snapshots -- --root <folder>` (no video playback on desktop).
- For testing, "All files access" was granted with `adb shell appops set app.snapshots MANAGE_EXTERNAL_STORAGE allow`;
  normal users get the in-app "Allow access" screen.

## Not yet tested
- Motorola g86 Power and the slow TB-X606F (Android 10, legacy storage path).
- Real rename/copy/move/delete/rotate on files (dialogs tested; the operations were not run on the user's photos).
- Photo frame running for hours; autostart after reboot (needs the app opened once).

## Next (resume here)
- User feedback on v0.1.0, then the untested items above (use a test folder for file operations).
