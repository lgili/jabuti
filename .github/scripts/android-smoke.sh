#!/usr/bin/env bash
# Installs the APK on the running emulator, opens Jabuti, and fails if it crashes or quits.
set -euo pipefail
apk="$1"
pkg=com.lgili.jabuti
adb install -r "$apk"
adb logcat -c
adb logcat -b crash -c
adb shell am start -W -n "$pkg/.MainActivity"
sleep 25
# The crash buffer names the process of every crash; the emulator's own apps crash too.
crashes=$(adb logcat -d -b crash)
echo "$crashes"
if echo "$crashes" | grep -q "Process: $pkg"; then
  echo "Jabuti crashed"
  exit 1
fi
if ! adb shell pidof "$pkg"; then
  adb logcat -d | tail -200
  echo "Jabuti is not running 25 s after launch"
  exit 1
fi
if adb logcat -d | grep "panicked at"; then
  exit 1
fi
echo "Jabuti is running."
