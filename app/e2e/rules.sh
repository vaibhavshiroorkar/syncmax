#!/usr/bin/env bash
# Network and power rules on the AVD syncmax_spike_api34 (emulator-5560),
# D29: the app's Kotlin watcher reports the emulator's charger and Wi-Fi
# to Rust, and a folder with every rule on waits and resumes. Also prints
# the WorkManager constraints the app scheduled. About 3 minutes once the
# APK is built. Logs: lab/.work/rules/.
#
# Needs: the AVD running on port 5560 (CLAUDE.md). Never touches
# emulator-5554. Leaves the emulator on AC power with Wi-Fi on.
set -euo pipefail
cd "$(dirname "$0")/.."
export MSYS_NO_PATHCONV=1
export PATH="$HOME/.cargo/bin:/c/Users/vaibh/dev/flutter/bin:$PATH"

DEV=emulator-5560
PKG=dev.syncmax.syncmax
ADB="$LOCALAPPDATA/Android/Sdk/platform-tools/adb.exe"
adb() { "$ADB" -s "$DEV" "$@"; }
OUT="$(cd .. && pwd)/lab/.work/rules"

say() { printf '[rules %s] %s\n' "$(date +%H:%M:%S)" "$*"; }
die() { say "FAILED: $*"; exit 1; }
state() { adb shell run-as "$PKG" cat files/rules/state 2>/dev/null || true; }
# Wait up to $2 seconds (default 30) for the folder to wait for exactly $1.
expect_state() {
  for _ in $(seq 1 "${2:-30}"); do
    [ "$(state)" = "$1" ] && { say "waits for: $1"; return 0; }
    sleep 1
  done
  die "expected \"$1\", the folder waits for \"$(state)\""
}
PHONE=
# Back to AC and Wi-Fi, and stop the phone half if the script fails early:
# its flutter process would otherwise go on and install over the next run.
restore() {
  adb emu power ac on >/dev/null || true
  adb shell svc wifi enable || true
  if [ -n "$PHONE" ] && kill -0 "$PHONE" 2>/dev/null; then
    taskkill //PID "$(cat "/proc/$PHONE/winpid")" //T //F >/dev/null 2>&1 || true
  fi
}
trap restore EXIT

[ "$(adb get-state 2>/dev/null)" = device ] || die "$DEV is not running (see CLAUDE.md)"
rm -rf "$OUT" && mkdir -p "$OUT"
restore

adb uninstall "$PKG" >/dev/null 2>&1 || true
adb install build/app/outputs/flutter-apk/app-debug.apk >/dev/null
# Or its dialog covers the app once there is a folder (D37).
adb shell pm grant "$PKG" android.permission.POST_NOTIFICATIONS
adb shell "mkdir -p /sdcard/SyncmaxTest"
bash e2e/grant.sh "$DEV" primary:SyncmaxTest >"$OUT/grant.log" 2>&1 \
  || die "SAF grant, see $OUT/grant.log"
adb shell "rm -rf /sdcard/SyncmaxTest/syncmax-selftest-*"
adb logcat -c

say "starting the phone half"
flutter test integration_test/rules_phone_test.dart -d "$DEV" >"$OUT/phone.log" 2>&1 &
PHONE=$!

# The first state comes once flutter test has built and started the app.
expect_state none 1200
adb shell dumpsys jobscheduler | grep -A12 "$PKG" | grep -iE "constraint|Required|charging|network" \
  >"$OUT/jobs.txt" || true
say "job constraints (see $OUT/jobs.txt):"; sed 's/^/    /' "$OUT/jobs.txt" | head -20

adb emu power ac off >/dev/null
expect_state charging
adb emu power ac on >/dev/null
expect_state none
adb shell svc wifi disable
expect_state wifi
adb shell svc wifi enable
expect_state none

adb shell "run-as $PKG sh -c 'echo ok > files/rules/end'"
wait "$PHONE" || die "phone half, see $OUT/phone.log"
adb logcat -d -s syncmax >"$OUT/logcat.txt"
say "Kotlin reported (see $OUT/logcat.txt):"; grep conditions "$OUT/logcat.txt" | sed 's/^/    /'
say "passed"
