#!/usr/bin/env bash
# Builds the Android APK (arm64-v8a) without Gradle:
#   cargo (libsnapshots.so) -> javac + d8 (classes.dex) -> aapt2 (manifest, icon) -> add lib + dex
#   -> zipalign -> apksigner (local key in keys/).
# Usage: scripts/build_apk.sh [--install]     (--install = adb install -r on the connected device)
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
proj="$(cd "$here/.." && pwd)"
. "$here/env.sh"
. "$here/env_android.sh"
cd "$proj"

ver="$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)"/\1/')"
code="$(grep -m1 'android:versionCode' android/AndroidManifest.xml | sed 's/.*"\(.*\)".*/\1/')"
AJAR="$ANDROID_HOME/platforms/android-36/android.jar"
out="$proj/target/apk"
rm -rf "$out" && mkdir -p "$out/stage/lib/arm64-v8a" "$out/classes" "$out/dex" "$out/res"

echo "== [1/6] cargo build (aarch64-linux-android, release) =="
# No local folder names in the published library (panic messages carry source paths).
# Most specific prefix last: rustc applies the last matching one.
ws="$(cygpath -w "$(cd "$proj/.." && pwd)")"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="--remap-path-prefix=$ws=ws --remap-path-prefix=$(cygpath -w "$CARGO_HOME")=cargo --remap-path-prefix=$(cygpath -w "$proj")=app"
cargo rustc --release --lib --crate-type cdylib --target aarch64-linux-android -p snapshots
cp target/aarch64-linux-android/release/libsnapshots.so "$out/stage/lib/arm64-v8a/"

echo "== [2/6] javac + d8 (Bridge, Main) =="
"$JAVA_HOME/bin/javac.exe" --release 11 -encoding UTF-8 -classpath "$AJAR" -d "$out/classes" java/src/app/snapshots/*.java
cmd //c "$(cygpath -w "$BT/d8.bat")" --release --min-api 29 --lib "$(cygpath -w "$AJAR")" --output "$(cygpath -w "$out/dex")" \
  $(find "$out/classes" -name '*.class' -exec cygpath -w {} \;)

echo "== [3/6] aapt2 (manifest + icon) =="
"$BT/aapt2.exe" compile --dir android/res -o "$out/res.zip"
"$BT/aapt2.exe" link -o "$out/base.apk" -I "$AJAR" --manifest android/AndroidManifest.xml \
  --version-name "$ver" --version-code "$code" "$out/res.zip"

echo "== [4/6] add native library + dex =="
(cd "$out/stage" && "$BT/aapt.exe" add -0 .so ../base.apk lib/arm64-v8a/libsnapshots.so > /dev/null)
(cd "$out/dex" && "$BT/aapt.exe" add "$out/base.apk" classes.dex > /dev/null)

echo "== [5/6] zipalign =="
"$BT/zipalign.exe" -f -P 16 4 "$out/base.apk" "$out/aligned.apk"

echo "== [6/6] sign =="
ks="$proj/keys/snapshots.keystore"
if [ ! -f "$ks" ]; then
  mkdir -p "$proj/keys"
  keytool -genkeypair -keystore "$ks" -storepass snapshots -keypass snapshots -alias snapshots \
    -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Snapshots" > /dev/null
fi
apk="$proj/target/Snapshots-$ver-arm64.apk"
"$BT/apksigner.bat" sign --ks "$ks" --ks-pass pass:snapshots --key-pass pass:snapshots --out "$apk" "$out/aligned.apk"
ls -l "$apk"
mkdir -p dist && cp "$apk" dist/

if [ "${1:-}" = "--install" ]; then
  echo "== adb install =="
  "$ADB" install -r "$apk"
fi
