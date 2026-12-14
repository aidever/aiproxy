#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_SDK_ROOT:?set path to Android SDK}" "${ANDROID_NDK_HOME:?set Android NDK root}"
TOOLS="${ANDROID_BUILD_TOOLS:-$ANDROID_SDK_ROOT/build-tools/35.0.0}"
PLATFORM="$ANDROID_SDK_ROOT/platforms/android-35/android.jar"
NDK="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
ABI="${1:-arm64-v8a}"
case "$ABI" in arm64-v8a) ARCH=arm64; CC_B=aarch64-linux-android26-clang;; x86_64) ARCH=amd64; CC_B=x86_64-linux-android26-clang;; *) exit 2;; esac
OUT="${OUT:-$(pwd)/output}"
mkdir -p "$OUT"
OUT="$(realpath "$OUT")"
W="$(mktemp -d "${TMPDIR:-/tmp}/jing-vpn-apk-XXXX")"
trap 'rm -rf "$W"' EXIT
mkdir -p "$W/lib/$ABI" "$W/classes" "$W/dex"
(
  cd native
  GOOS=android GOARCH="$ARCH" CGO_ENABLED=1 CC="$NDK/$CC_B" go build -buildvcs=false -mod=readonly -trimpath -tags "with_gvisor cmfa" -buildmode=c-shared -ldflags '-s -w -extldflags=-Wl,-z,max-page-size=16384' -o "$W/lib/$ABI/libjingvpn.so" .
)
rm -f "$W/lib/$ABI/libjingvpn.h"
"$TOOLS/aapt2" compile --dir res -o "$W/res.zip"
"$TOOLS/aapt2" link -I "$PLATFORM" --manifest AndroidManifest.xml -o "$W/raw.apk" "$W/res.zip"
find java -name '*.java' > "$W/srcs"
if command -v javac >/dev/null; then
  javac --release 8 -classpath "$PLATFORM" -d "$W/classes" @"$W/srcs"
elif [ -n "${ECJ_JAR:-}" ]; then
  java -jar "$ECJ_JAR" -proc:none -source 1.8 -target 1.8 -classpath "$PLATFORM" -d "$W/classes" @"$W/srcs"
else
  echo "Set ECJ_JAR or install JDK 17+" >&2; exit 2
fi
(cd "$W/classes" && zip -q -r "$W/classes.jar" .)
"$TOOLS/d8" --min-api 26 --lib "$PLATFORM" --output "$W/dex" "$W/classes.jar"
(cd "$W/dex" && zip -q -0 "$W/raw.apk" classes.dex)
(cd "$W" && zip -q -0 "$W/raw.apk" "lib/$ABI/libjingvpn.so")
"$TOOLS/zipalign" -P 16 -f 4 "$W/raw.apk" "$W/aligned.apk"
if [ -z "${KEYSTORE:-}" ]; then
  KEYSTORE="$OUT/../jing-vpn-test-local.jks"
  if [ ! -e "$KEYSTORE" ]; then
    keytool -genkeypair -keystore "$KEYSTORE" -storepass android -keypass android -alias jingvpn -keyalg RSA -keysize 2048 -validity 365 -dname 'CN=Jing VPN Local Beta'
    chmod 600 "$KEYSTORE"
  fi
fi
APK="$OUT/Jing-Android-VPN-Test-$ABI.apk"
"$TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-key-alias "${KEY_ALIAS:-jingvpn}" --ks-pass "pass:${KEY_PASSWORD:-android}" --v4-signing-enabled false --out "$APK" "$W/aligned.apk"
"$TOOLS/apksigner" verify --verbose --print-certs "$APK"
"$TOOLS/zipalign" -c -P 16 4 "$APK"
printf '%s\n' "$APK"
