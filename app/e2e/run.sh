#!/usr/bin/env bash
# M4 step 9, end to end: the Windows app and the Android app on the AVD
# syncmax_spike_api34 (emulator-5560) pair by QR and sync both ways, once
# through a WorkManager job. Runs the two halves (integration_test/e2e_*)
# at once and passes files between them. Takes 10 to 20 minutes, most of
# it building; run it in the background. Logs: lab/.work/e2e/.
#
# Needs: the AVD running on port 5560 (CLAUDE.md) and UDP port 45171 free.
# Never touches emulator-5554.
set -euo pipefail
cd "$(dirname "$0")/.."
export MSYS_NO_PATHCONV=1
export PATH="$HOME/.cargo/bin:/c/Users/vaibh/dev/flutter/bin:$PATH"

DEV=emulator-5560
PKG=dev.syncmax.syncmax
ADB="$LOCALAPPDATA/Android/Sdk/platform-tools/adb.exe"
adb() { "$ADB" -s "$DEV" "$@"; }
OUT="$(cd .. && pwd)/lab/.work/e2e"
PHONE_DIR=/sdcard/SyncmaxTest

say() { printf '[e2e %s] %s\n' "$(date +%H:%M:%S)" "$*"; }
die() { say "FAILED: $*"; exit 1; }

# Wait up to $1 seconds for the command in the rest of the arguments.
wait_for() {
  local limit=$1; shift
  local end=$((SECONDS + limit))
  until "$@" >/dev/null 2>&1; do
    [ $SECONDS -lt $end ] || return 1
    # Stop early if either half has already ended.
    jobs -r | grep -q . || return 1
    sleep 2
  done
}
# `adb shell` joins its arguments and the device shell splits them again,
# so a command with its own quotes goes over as one string.
signal() { adb shell "run-as $PKG sh -c 'mkdir -p files/e2e && echo ok > files/e2e/$1'"; }
phone_has() { adb shell run-as "$PKG" test -f "files/e2e/$1"; }
phone_file() { adb shell test -f "$PHONE_DIR/$1"; }

[ "$(adb get-state 2>/dev/null)" = device ] || die "$DEV is not running (see CLAUDE.md)"
rm -rf "$OUT" && mkdir -p "$OUT"

say "phone: empty $PHONE_DIR, grant it to the app with the SAF self-test"
adb shell "rm -rf $PHONE_DIR && mkdir -p $PHONE_DIR"
(flutter build apk --debug --target-platform android-x64 >"$OUT/apk.log" 2>&1) \
  || die "apk build, see $OUT/apk.log"
# A fresh install: the periodic job of an earlier run (every 15 min) would
# otherwise fire at any time, also while the test checks the UI is stopped.
adb uninstall "$PKG" >/dev/null 2>&1 || true
adb install build/app/outputs/flutter-apk/app-debug.apk >/dev/null
# Or its dialog covers the app once there is a folder (D37).
adb shell pm grant "$PKG" android.permission.POST_NOTIFICATIONS
adb shell run-as "$PKG" rm -rf files/e2e
bash e2e/grant.sh "$DEV" primary:SyncmaxTest >"$OUT/grant.log" 2>&1 \
  || die "SAF grant and self-test, see $OUT/grant.log"
adb shell "rm -rf $PHONE_DIR/syncmax-selftest-*"
adb logcat -c

say "starting both halves"
flutter test integration_test/e2e_phone_test.dart -d "$DEV" >"$OUT/phone.log" 2>&1 &
PHONE=$!
# Two `flutter test` runs in one project share the generated test entry
# point under build/, so the PC half builds only once the phone half runs.
wait_for 1500 grep -q "phone half: join" "$OUT/phone.log" || die "the phone half never started (phone.log)"
# A home of its own, or a Syncmax in use on this PC takes the start (D53).
mkdir -p "$OUT/home-window"
SYNCMAX_HOME="$(cygpath -w "$OUT/home-window")" SYNCMAX_E2E_DIR="$(cygpath -w "$OUT")" \
  flutter test integration_test/e2e_pc_test.dart -d windows >"$OUT/pc.log" 2>&1 &
PC=$!
trap 'kill $PHONE $PC 2>/dev/null || true; adb logcat -d -s syncmax WM-WorkerWrapper >"$OUT/logcat.txt" || true' EXIT

wait_for 1500 test -f "$OUT/pair.png" || die "the PC never wrote the QR (pc.log)"
say "PC showed its QR; passing the PNG to the phone"
adb push "$(cygpath -w "$OUT/pair.png")" /data/local/tmp/syncmax-pair.png >/dev/null
signal_png() {
  adb shell "run-as $PKG sh -c 'mkdir -p files/e2e && cp /data/local/tmp/syncmax-pair.png files/e2e/pair.png.part && mv files/e2e/pair.png.part files/e2e/pair.png'"
}
wait_for 1500 signal_png || die "could not hand the PNG to the phone app"

wait_for 600 phone_has joined || die "the phone never joined (phone.log)"
say "paired"
wait_for 300 phone_file from-pc.txt || die "from-pc.txt never reached the phone"
say "PC to phone: from-pc.txt is in $PHONE_DIR"
[ "$(adb shell cat $PHONE_DIR/from-pc.txt | tr -d '\r')" = "made on the pc" ] || die "from-pc.txt content"

# Another app on the phone makes a file in the synced folder.
adb shell "echo made on the phone > $PHONE_DIR/from-phone.txt"
wait_for 300 test -f "$OUT/pc-folder/from-phone.txt" || die "from-phone.txt never reached the PC"
say "phone to PC, live: from-phone.txt is on the PC"

# Empty folders (D57), and no file for them on either side.
phone_dir() { adb shell test -d "$PHONE_DIR/$1"; }
no_phone_dir() { ! phone_dir "$1"; }
mkdir -p "$OUT/pc-folder/pc-empty/inner"
wait_for 300 phone_dir pc-empty/inner || die "the PC's empty folder never reached the phone"
[ -z "$(adb shell "find $PHONE_DIR/pc-empty -type f")" ] || die "a file came with the empty folder"
adb shell mkdir "$PHONE_DIR/phone-empty"
wait_for 300 test -d "$OUT/pc-folder/phone-empty" || die "the phone's empty folder never reached the PC"
[ -z "$(ls -A "$OUT/pc-folder/phone-empty")" ] || die "something is in the phone's empty folder on the PC"
adb shell rmdir "$PHONE_DIR/phone-empty"
wait_for 300 test ! -e "$OUT/pc-folder/phone-empty" || die "the folder deleted on the phone is still on the PC"
rm -r "$OUT/pc-folder/pc-empty"
wait_for 300 no_phone_dir pc-empty || die "the folder deleted on the PC is still on the phone"
say "empty folders: made and deleted on each side, and the other followed"

signal stop
wait_for 120 phone_has stopped || die "the phone app did not stop its daemon"
adb shell "echo made while syncmax was closed > $PHONE_DIR/from-phone-job.txt"
# The UI's daemon is off: the file must not reach the PC on its own, even
# after a rescan (30 s) would have found it.
sleep 40
[ ! -e "$OUT/pc-folder/from-phone-job.txt" ] || die "the file synced with the daemon stopped"
say "with the daemon stopped, from-phone-job.txt stayed on the phone for 40 s"
signal bg
wait_for 600 test -f "$OUT/pc-folder/from-phone-job.txt" || die "the job's file never reached the PC"
say "phone to PC, WorkManager job: from-phone-job.txt is on the PC"
# A job that synced reports the reason "synced" (not "nothing to sync").
job_synced() { "$ADB" -s "$DEV" logcat -d -s syncmax | tr -d "\r" | grep -E "sync job: synced=true after [0-9.]+ s: synced$"; }
wait_for 600 job_synced || die "no report from a job that synced"
job_synced | tail -1
touch "$OUT/end"
signal end

wait $PC || die "the PC half failed (pc.log)"
wait $PHONE || die "the phone half failed (phone.log)"
say "PASSED: paired by QR, synced both ways, once through WorkManager"
