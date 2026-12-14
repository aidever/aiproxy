#!/usr/bin/env bash
# Only synthetic controls from the throwaway local emulator are captured.
set -u
: "${RUNNER_TEMP:?}" "${ANDROID_SERIAL:?}"
if [ "$ANDROID_SERIAL" != emulator-5554 ] || [ "$(timeout 3 adb shell getprop ro.kernel.qemu | tr -d '\r')" != 1 ]; then
    exit 1
fi
diagnostics="$RUNNER_TEMP/jing-diagnostics"
mkdir -p "$diagnostics"
# Keep the earliest failure at the point where the app had focus.
test ! -s "$diagnostics/visible-window.png" || exit 0
timeout 5 adb exec-out screencap -p > "$diagnostics/visible-window.png"
timeout 4 adb shell dumpsys activity activities | grep -E 'mResumedActivity|topResumedActivity|mLastPausedActivity|ActivityRecord|mFocusedApp|mCurrentFocus' | head -80 > "$diagnostics/activity.txt"
timeout 3 adb shell dumpsys window windows | grep -E 'mFocusedApp|mCurrentFocus|mTopFocusedDisplayId|mObscuringWindow' | head -40 >> "$diagnostics/activity.txt"
timeout 5 adb logcat -d -t 480 -s chromium JingVpn JingVpnProbe AndroidRuntime Tauri wry WebViewFactory ActivityTaskManager | tail -220 > "$diagnostics/device-log.txt"
timeout 8 adb shell uiautomator dump /sdcard/jing-diagnostics.xml >/dev/null && timeout 4 adb exec-out cat /sdcard/jing-diagnostics.xml > "$diagnostics/window.xml"
head -12 "$diagnostics/activity.txt"
exit 0
