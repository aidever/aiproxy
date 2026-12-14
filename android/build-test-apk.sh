#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
here="$(cd -- "$(dirname -- "$0")" && pwd)"
: "${ANDROID_BUILD_TOOLS:?Point to Android SDK build-tools 35.0.0, e.g. SDK/build-tools/35.0.0}"
: "${ANDROID_PLATFORM_JAR:?Point to the Android SDK platforms/android-35/android.jar}"
: "${ECJ_JAR:?Point to org.eclipse.jdt:ecj:3.40.0 JAR from Maven Central}"
: "${JING_ANDROID_TEST_KEYSTORE:?Point to a private test JKS outside the source tree. See README.}"
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes" "$work/dex"
"$ANDROID_BUILD_TOOLS/aapt2" compile --dir "$here/app/res" -o "$work/res.zip"
"$ANDROID_BUILD_TOOLS/aapt2" link -I "$ANDROID_PLATFORM_JAR" --manifest "$here/app/AndroidManifest.xml" -o "$work/raw.apk" "$work/res.zip"
java -jar "$ECJ_JAR" -encoding UTF-8 -source 1.8 -target 1.8 -classpath "$ANDROID_PLATFORM_JAR" -d "$work/classes" "$here"/app/src/cn/jingproxy/remote/*.java
find "$work/classes" -name '*.class' -print0 | xargs -0 "$ANDROID_BUILD_TOOLS/d8" --lib "$ANDROID_PLATFORM_JAR" --min-api 26 --output "$work/dex"
python3 - "$work" <<'PY'
import pathlib, zipfile, sys
w=pathlib.Path(sys.argv[1])
with zipfile.ZipFile(w / 'raw.apk', 'a', compression=zipfile.ZIP_STORED) as out:
    out.write(w / 'dex/classes.dex', 'classes.dex')
PY
"$ANDROID_BUILD_TOOLS/zipalign" -f -p 4 "$work/raw.apk" "$work/aligned.apk"
out="${1:-Jing-Android-Remote-Test.apk}"
"$ANDROID_BUILD_TOOLS/apksigner" sign --ks "$JING_ANDROID_TEST_KEYSTORE" --ks-key-alias jingtest --ks-pass pass:android --key-pass pass:android --out "$out" "$work/aligned.apk"
"$ANDROID_BUILD_TOOLS/apksigner" verify --verbose --print-certs "$out"
