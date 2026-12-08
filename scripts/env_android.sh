# Source this after env.sh: . scripts/env.sh && . scripts/env_android.sh   (Git Bash)
# Cross-compiles for arm64 Android (minSdk 29 = Android 10, the TB-X606F).
_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
export ANDROID_HOME="$_root/tools_android/android-sdk"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/29.0.14206865"
export ANDROID_NDK_ROOT="$ANDROID_NDK_HOME"
export JAVA_HOME="$_root/tools_android/jdk/jdk-17.0.20+8"
export ANDROID_USER_HOME="$_root/tools_android/android-user-home"
export ANDROID_API=29
_llvm="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/windows-x86_64/bin"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$_llvm/aarch64-linux-android${ANDROID_API}-clang.cmd"
export CC_aarch64_linux_android="$_llvm/aarch64-linux-android${ANDROID_API}-clang.cmd"
export CXX_aarch64_linux_android="$_llvm/aarch64-linux-android${ANDROID_API}-clang++.cmd"
export AR_aarch64_linux_android="$_llvm/llvm-ar.exe"
export BT="$ANDROID_HOME/build-tools/36.0.0"
export ADB="$ANDROID_HOME/platform-tools/adb.exe"
export PATH="$_llvm:$JAVA_HOME/bin:$PATH"
unset _root _llvm
