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

## v0.1.1 (2026-12-14) — pinch to go back
- Viewer: pinch in at normal size -> the picture shrinks (down to 45%) with a hint pill; let go below 85%
  -> back to the grid of the folder / year now shown (Timeline: the Timeline), with that picture revealed.
  Let go above 85% -> springs back. Zooming out of a zoomed-in picture stops at full size (no accidental close).
- Back (button / Android Back) now also returns to the folder / year now shown, not the one the viewer was opened from.
- Desktop driver test passed (`--steps viewer_photo,viewer_next_group,viewer_pinch_back`: opened 2025, swiped to
  2023, pinch back -> 2023 grid). Driver now waits for the library also when only some steps run.
- NOT yet tested with real fingers on a tablet (no device connected on 2026-12-14).
- build_apk.sh remaps local source paths (v0.1.0's library carried local build folder paths); APK scan clean.
- APK: dist/Snapshots-0.1.1-arm64.apk.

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

## v0.1.2 (2026-12-21) — crop
- Viewer: Crop button (photos). Drag corners, edges or the middle of the box; ratios Free / Original /
  Square / 4:3 / 16:9 (turned to match a tall picture); Reset; Save… asks "Save as a new copy"
  ("name (cropped).ext" beside it, original untouched) or "Replace the original" (red, no undo).
  Android Back: closes the question, then leaves crop. HEIC and other kinds: new JPEG copy only.
- Bridge.crop: BitmapRegionDecoder on the stored pixels (orientation tag kept, so no turning and no
  second copy in memory), JPEG/WebP quality 95, PNG lossless; written beside the original first, read
  back and size-checked, then swapped in with one rename. Date taken, camera and GPS tags copied.
  Mirrored photos (orientation 2/4/5/7) are refused. largeHeap on for big photos.
- Tests: fileops self-test now 14 checks, ALL PASSED on Idea Tab Pro (crop upright as copy, crop of a
  180-turned photo over the original, crop of a 90-turned photo as copy; pixels checked as shown).
  Desktop driver: steps viewer_crop, crop_ask (screens); crop_do_copy / crop_do_replace change files,
  so they run only when named (use --root on a test folder). Tablet screens checked.
- NOT yet tested: real-finger dragging on the tablet; a big (50 MP) photo on the slow TB-X606F; HEIC.

## v0.1.3 (2026-12-29) — Tools menu, colours, Back x3 closes; released
- Viewer: Crop button became Tools: Crop / Adjust colours / Black & white / Negative (the last two open the
  same screen with that button on). Sliders: Brightness, Contrast, Saturation, Warmth; Reset; hold the
  picture to see the original; Save... = new copy "name (adjusted).ext" or replace (same question as crop).
- adjust.rs: everything is one colour matrix, applied to a 1280 px preview and by Bridge.adjust to the
  full picture, in place. Saved in sRGB; an HDR photo loses its brightness map (gainmap).
  Bridge.write is now the shared safe writer for crop and adjust; it refuses if the orientation tag is lost.
- Back tapped 3 times (at most 1.5 s apart) closes the app; toasts say so; a held button doesn't count;
  not while files are being changed.
- Tested on the PC: 7 unit tests, screens in phone / tablet / sideways phone sizes, saving as copy + replace.
- Tested on the TB-X606F (Android 10): fileops_test.sh 16/16 (also the reworked crop saving), the new
  screens, Back x1 / x2 stay open and x3 closes (adb key events).
- User tried it on the TB-X606F: works.
- Open: Idea Tab Pro (Android 16), HEIC, 50 MP photos.
