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
PYTHON="${PYTHON:-python3}"
work="$(mktemp -d)"
# The CLI removes protocol-asset for Android. Restore only its own edit so a
# later cargo build / IPC export on the same checkout keeps desktop semantics.
cp src-tauri/Cargo.toml "$work/before.toml"
cleanup() {
  "$PYTHON" - "$work/before.toml" <<'RESTORE'
from pathlib import Path
import sys
original = Path(sys.argv[1]).read_bytes()
manifest = Path("src-tauri/Cargo.toml")
android = original.replace(b'features = ["protocol-asset"]', b'features = []', 1)
if android != original and manifest.read_bytes() == android:
    manifest.write_bytes(original)
RESTORE
  rm -rf "$work"
}
trap cleanup EXIT
pnpm exec tauri android init --ci --skip-targets-install
"$PYTHON" scripts/android-overlay.py
JNI="$(pwd)/src-tauri/gen/android/app/src/main/jniLibs"
mkdir -p "$JNI/$APK_ABI"
(
  cd src-tauri/android-vpn/native
  GOOS=android GOARCH="$ARCH" CGO_ENABLED=1 CC="$LLVM/$COMPILER"     go build -buildvcs=false -mod=readonly -trimpath -tags 'with_gvisor cmfa'     -buildmode=c-shared -ldflags '-s -w -extldflags=-Wl,-z,max-page-size=16384'     -o "$work/libjingvpn.so" .
)
cp "$work/libjingvpn.so" "$JNI/$APK_ABI/libjingvpn.so"
# CI can retry transient remote dependency fetches without masking compiler failures.
if [ "${JING_RETRY_REMOTE_DOWNLOADS:-0}" != 1 ]; then
  pnpm exec tauri android build --target "$ABI" --apk "$@"
  exit
fi
retry_log="$work/tauri-build.log"
for attempt in 1 2 3; do
  if pnpm exec tauri android build --target "$ABI" --apk "$@" 2>&1 | tee "$retry_log"; then
    exit 0
  fi
  if [ "$attempt" = 3 ] || ! grep -Eiq '(HTTP[^[:cntrl:]]*|status code )(429|502|503|504)([^0-9]|$)|Too Many Requests|Could not (GET|HEAD)[^[:cntrl:]]*(timed out|Connection reset)|Read timed out|Connect timed out' "$retry_log"; then
    exit 1
  fi
  delay=$((attempt * 15))
  printf 'Transient dependency download failure; retrying in %ss (%s/3).\n' "$delay" "$attempt" >&2
  sleep "$delay"
done
