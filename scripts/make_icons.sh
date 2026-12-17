#!/usr/bin/env bash
# Make every app icon size from the sources in app/icon/.
# Uses the Tauri CLI's icon command only as an SVG rasterizer; it is the
# tool Readmax uses, so the two apps' icons render alike. Needs node (npx).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT

# app-icon.json names its SVGs relative to the current folder.
(cd "$root/app/icon" && npx --yes @tauri-apps/cli@2.13.0 icon app-icon.json -o "$out")

res="$root/app/android/app/src/main/res"
cp -r "$out"/android/. "$res"/
cp "$out/icon.ico" "$root/app/windows/runner/resources/app_icon.ico"
cp "$out/icon.ico" "$root/app/assets/tray.ico"
# For the README pages here and in syncmax-releases.
cp "$out/128x128@2x.png" "$root/app/icon/icon-256.png"
echo "icons written to app/android, app/windows, app/assets and app/icon"
