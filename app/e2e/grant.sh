#!/usr/bin/env bash
# Grant the debug app a SAF folder through the real system picker, and run
# the Fs conformance suite on it (the debug self-test in MainActivity).
# Usage: grant.sh DEVICE DOC_ID, e.g. grant.sh emulator-5560 primary:SyncmaxTest
# The folder must exist. Prints the self-test report; exits 1 if it failed.
set -euo pipefail
export MSYS_NO_PATHCONV=1
DEV=$1
START=$2
ADB="$LOCALAPPDATA/Android/Sdk/platform-tools/adb.exe"
adb() { "$ADB" -s "$DEV" "$@"; }

# Centre of the element whose text is $1 in the current screen, as "x y".
centre() {
  adb shell uiautomator dump /sdcard/syncmax-ui.xml >/dev/null
  adb shell cat /sdcard/syncmax-ui.xml | tr '>' '\n' | grep "text=\"$1\"" \
    | grep -oE 'bounds="\[[0-9]+,[0-9]+\]\[[0-9]+,[0-9]+\]"' | head -1 \
    | sed -E 's/bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]"/\1 \2 \3 \4/' \
    | awk '{ print int(($1 + $3) / 2), int(($2 + $4) / 2) }'
}

tap_text() {
  local xy=""
  for _ in $(seq 1 15); do
    xy=$(centre "$1" || true)
    [ -n "$xy" ] && break
    sleep 1
  done
  [ -n "$xy" ] || { echo "no \"$1\" on screen" >&2; return 1; }
  # shellcheck disable=SC2086
  adb shell input tap $xy
}

adb logcat -c
adb shell am force-stop dev.syncmax.syncmax
adb shell am start -n dev.syncmax.syncmax/.MainActivity \
  --ez syncmax.selftest true --es syncmax.selftest.start "$START" >/dev/null
tap_text "USE THIS FOLDER"
tap_text "ALLOW"
for _ in $(seq 1 90); do
  report=$(adb logcat -d -s syncmax | grep "selftest returned" || true)
  [ -n "$report" ] && break
  sleep 2
done
echo "${report:-no selftest report in logcat}"
adb shell am force-stop dev.syncmax.syncmax
echo "$report" | grep -q "selftest ok"
