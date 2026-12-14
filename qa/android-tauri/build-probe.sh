#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$(realpath -m "${1:-$here/probe.apk}")"
tools="${ANDROID_BUILD_TOOLS:-${ANDROID_HOME:?}/build-tools/35.0.0}"
jar="${ANDROID_PLATFORM_JAR:-${ANDROID_HOME:?}/platforms/android-35/android.jar}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes" "$work/dex"
if command -v javac >/dev/null; then
  javac --release 8 -encoding UTF-8 -cp "$jar" -d "$work/classes" "$here/probe/Probe.java"
else
  java -jar "${ECJ_JAR:?No javac: provide the path to ECJ 3.40.0}" -encoding UTF-8 -source 1.8 -target 1.8 -classpath "$jar" -d "$work/classes" "$here/probe/Probe.java"
fi
"$tools/d8" --min-api 26 --lib "$jar" --output "$work/dex" "$work/classes/cn/jingproxy/vpn/probe/Probe.class"
"$tools/aapt2" link -o "$work/unsigned.apk" --manifest "$here/probe/AndroidManifest.xml" -I "$jar"
( cd "$work/dex"; zip -q "$work/unsigned.apk" classes.dex )
"$tools/zipalign" -p -f 4 "$work/unsigned.apk" "$work/aligned.apk"
keytool -genkeypair -keystore "$work/test.jks" -storepass android -keypass android -alias probe -keyalg RSA -keysize 2048 -validity 1 -dname 'CN=Jing loopback test probe' >/dev/null
"$tools/apksigner" sign --ks "$work/test.jks" --ks-pass pass:android --key-pass pass:android --out "$out" "$work/aligned.apk"
"$tools/apksigner" verify "$out"
