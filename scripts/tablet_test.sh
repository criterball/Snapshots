#!/usr/bin/env bash
# Runs the in-app test driver on the connected device and copies the screenshots + metrics to
# temp/snap_shots/<prefix>. No touches: the app walks its own screens. Media volume is set to 0 first.
# Usage: scripts/tablet_test.sh [prefix] [steps,comma,separated]
set -uo pipefail
export MSYS_NO_PATHCONV=1   # keep /sdcard paths as they are (Git Bash would rewrite them)
ADB=/d/Claude_Code_Home/tools_android/android-sdk/platform-tools/adb.exe
pre="${1:-t1_}"
steps="${2:-}"
out=/d/Claude_Code_Home/temp/snap_shots/$pre
mkdir -p "$out"
"$ADB" shell input keyevent KEYCODE_WAKEUP
"$ADB" shell wm dismiss-keyguard
"$ADB" shell cmd audio set-volume 3 0 > /dev/null 2>&1
vol=$("$ADB" shell cmd media_session volume --stream 3 --get 2>/dev/null | grep -o 'volume is [0-9]*' | grep -o '[0-9]*$')
echo "music volume: ${vol:-?}"
if [ "${vol:-1}" != "0" ]; then echo "volume not 0: stopping (no sound tests)"; exit 1; fi
"$ADB" shell am force-stop app.snapshots
"$ADB" shell run-as app.snapshots rm -rf files/shots; "$ADB" shell run-as app.snapshots mkdir -p files
args="--prefix $pre"
[ -n "$steps" ] && args="$args --steps $steps"
echo "$args" | "$ADB" shell run-as app.snapshots sh -c "'cat > files/shots-args.txt'"
"$ADB" shell am start -n app.snapshots/.Main > /dev/null
for i in $(seq 1 240); do
  sleep 1
  if ! "$ADB" shell pidof app.snapshots > /dev/null; then break; fi
done
echo "finished after ~${i}s"
for f in $("$ADB" shell run-as app.snapshots ls files/shots | tr -d '\r'); do
  "$ADB" exec-out run-as app.snapshots cat "files/shots/$f" > "$out/$f"
done
ls "$out"
cat "$out/${pre}metrics.txt" 2>/dev/null
"$ADB" shell run-as app.snapshots cat files/last-panic.txt 2>/dev/null | head -20
