#!/usr/bin/env bash
# Installs the APK on the running emulator, opens Jabuti, and fails if it crashes or quits.
set -euo pipefail
apk="$1"
adb install -r "$apk"
adb logcat -c
adb shell am start -W -n com.lgili.jabuti/.MainActivity
sleep 25
if ! adb shell pidof com.lgili.jabuti; then
  adb logcat -d | tail -200
  echo "Jabuti is not running 25 s after launch"
  exit 1
fi
if adb logcat -d | grep -E "FATAL EXCEPTION|panicked at"; then
  adb logcat -d | tail -200
  exit 1
fi
echo "Jabuti is running."
