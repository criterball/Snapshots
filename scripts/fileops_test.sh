#!/usr/bin/env bash
# File-operation self-test on the connected device (ANDROID_SERIAL picks one): pushes six made-up
# pictures to Pictures/SnapshotsTest, runs `--selftest fileops` (rename, copy, move, rotate, delete,
# free names, refuse overwrite, clean-up) and prints the report. Never touches other folders.
set -uo pipefail
export MSYS_NO_PATHCONV=1   # keep /sdcard paths as they are (Git Bash would rewrite them)
ADB=/d/Claude_Code_Home/tools_android/android-sdk/platform-tools/adb.exe
imgs=D:/Claude_Code_Home/temp/snap_testpics
[ -f "$imgs/t6.jpg" ] || { echo "make the pictures first (cargo run --example make_test_jpegs)"; exit 1; }
"$ADB" shell mkdir -p /sdcard/Pictures/SnapshotsTest
for f in "$imgs"/t*.jpg; do "$ADB" push "$f" /sdcard/Pictures/SnapshotsTest/ > /dev/null; done
"$ADB" shell am force-stop app.snapshots
"$ADB" shell run-as app.snapshots mkdir -p files
"$ADB" shell run-as app.snapshots rm -f files/shots/fileops.txt
echo "--selftest fileops" | "$ADB" shell run-as app.snapshots sh -c "'cat > files/shots-args.txt'"
"$ADB" shell am start -n app.snapshots/.Main > /dev/null
for i in $(seq 1 120); do sleep 1; "$ADB" shell pidof app.snapshots > /dev/null || break; done
"$ADB" shell run-as app.snapshots cat files/shots/fileops.txt
echo "--- leftovers on the device (should be none):"
"$ADB" shell ls -d /sdcard/Pictures/SnapshotsTest /sdcard/Pictures/SnapshotsTest2 2>&1 | grep -v 'No such' || true
