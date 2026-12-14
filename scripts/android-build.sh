#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_HOME:?${ANDROID_SDK_ROOT:+set ANDROID_HOME to ANDROID_SDK_ROOT} Android SDK is required}"
NDK_HOME="${NDK_HOME:-${ANDROID_NDK_HOME:-}}"
: "${NDK_HOME:?set the Android NDK path}"
export NDK_HOME ANDROID_NDK_HOME="$NDK_HOME"
HOST=linux-x86_64
case "$(uname -s)" in Darwin) HOST=darwin-x86_64;; Linux) ;; *) echo "Use Linux or macOS to build." >&2; exit 2;; esac
LLVM="$NDK_HOME/toolchains/llvm/prebuilt/$HOST/bin"
ABI="${1:-aarch64}"
if [ "$#" -gt 0 ]; then shift; fi
case "$ABI" in
  aarch64) ARCH=arm64; APK_ABI=arm64-v8a; COMPILER=aarch64-linux-android26-clang;;
  x86_64) ARCH=amd64; APK_ABI=x86_64; COMPILER=x86_64-linux-android26-clang;;
  *) echo "Usage: $0 [aarch64|x86_64] [Tauri build options]" >&2; exit 2;;
esac
pnpm exec tauri android init --ci --skip-targets-install
PYTHON="${PYTHON:-python3}"
"$PYTHON" scripts/android-overlay.py
JNI="$(pwd)/src-tauri/gen/android/app/src/main/jniLibs"
mkdir -p "$JNI/$APK_ABI"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
(
  cd src-tauri/android-vpn/native
  GOOS=android GOARCH="$ARCH" CGO_ENABLED=1 CC="$LLVM/$COMPILER"     go build -buildvcs=false -mod=readonly -trimpath -tags 'with_gvisor cmfa'     -buildmode=c-shared -ldflags '-s -w -extldflags=-Wl,-z,max-page-size=16384'     -o "$work/libjingvpn.so" .
)
cp "$work/libjingvpn.so" "$JNI/$APK_ABI/libjingvpn.so"
pnpm exec tauri android build --target "$ABI" --apk "$@"
