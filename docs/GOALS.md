# Snapshots — goals

A quick photo and video viewer for Android phones and tablets (Moto g86 Power, Lenovo Idea Tab Pro
TB373FU, Lenovo TB-X606F). Primarily a viewer: few options, nothing complicated.

## Asked for (2026-12-08)
1. Rust if possible. -> Rust + egui (same fork as ChronoSort/OculusLiber), small Java bridge.
2. Views: by year, by folder, all (Timeline). DONE v0.1.0
3. Filter: photos only / videos only / both. DONE
4. Videos load quickly even on slow devices. DONE: MediaPlayer (hardware) into a GL texture; poster first.
5. Swipe left/right = next/previous; swipe up/down = next/previous folder (year, month). DONE
6. Photo frame: pick folders, slideshow, tablet left plugged in; no frames or borders. DONE
   (fill screen edge to edge by default, keep screen on, optional autostart, shuffle, interval).
7. Basics: rotate, rename, copy, move, delete (permanent, no bin/history), share, info. DONE
8. Not too many options.
9. Keep-awake setting the user can choose. DONE (Never / Photo frame and videos / Always).

## Learned from (Lumen audit, Fossify Gallery, Aves)
- MediaStore index + system thumbnail cache (loadThumbnail) instead of decoding: instant grids.
- Screen-size first frame while the video player starts; never preload neighbouring videos (heat/memory).
- Permanent delete with one confirmation; "All files access" so file work needs no per-file prompts.

## Ideas for later (not built)
- Fast-scroll handle with year/month bubble you can drag.
- Hide/exclude folders.
- Photo frame schedule (night off), clock overlay option.
- Wide-screen (landscape tablet) side-by-side layout.
