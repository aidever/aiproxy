#!/usr/bin/env bash
set -euo pipefail
: "${ANDROID_HOME:?}" "${RUNNER_TEMP:?}"
emu="$ANDROID_HOME/emulator/emulator"
serial=emulator-5554
export ANDROID_SERIAL="$serial"
pid=
cleanup() {
    timeout 8 adb -s "$serial" emu kill >/dev/null 2>&1 || true
    if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; fi
}
trap cleanup EXIT
adb start-server
"$emu" -version
"$emu" -accel-check
"$emu" -list-avds
df -h "$RUNNER_TEMP" "${ANDROID_AVD_HOME:-$HOME/.android}"
connected=0
for gpu in swiftshader off; do
    log="$RUNNER_TEMP/jing-emulator-$gpu.log"
    "$emu" -avd jing-tauri-ci -port 5554 -memory 2048 -no-window -noaudio -no-boot-anim \
        -no-snapshot -gpu "$gpu" -feature -Vulkan -accel on -verbose >"$log" 2>&1 &
    pid=$!
    for _ in $(seq 1 90); do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        if [ "$(adb -s "$serial" get-state 2>/dev/null || true)" = device ]; then
            connected=1
            break
        fi
        sleep 2
    done
    if [ "$connected" = 1 ]; then break; fi
    adb devices -l
    tail -150 "$log"
    cleanup
    wait "$pid" || true
    pid=
done
test "$connected" = 1
for _ in $(seq 1 150); do
    ready="$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r' || true)"
    if [ "$ready" = 1 ]; then break; fi
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 2
done
if [ "$ready" != 1 ]; then
    adb devices -l
    tail -150 "$log"
    exit 1
fi
adb shell input keyevent 82
adb shell settings put global window_animation_scale 0
adb shell settings put global transition_animation_scale 0
adb shell settings put global animator_duration_scale 0
for suite in smoke.py smoke-ai.py; do
    if timeout 210 python3 -u "qa/android-tauri/$suite" "$1" "$2"; then continue; fi
    timeout 40 bash qa/android-tauri/capture.sh || true
    timeout 8 adb logcat -d -s JingVpn JingVpnProbe AndroidRuntime chromium | tail -180
    tail -100 "$log"
    exit 1
done
