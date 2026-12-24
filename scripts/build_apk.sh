#!/usr/bin/env bash
# Build the release APK for a GitHub release, without this PC's folders in
# it, and scan it. Writes lab/.work/syncmax-<version>-arm64.apk, or
# ...-test-arm64.apk if that version is out and this is not its commit.
#
# A plain `flutter build apk` puts the builder's user name into the app
# (2026-12-23: 782 Rust panic paths and one Dart address). Two fixes:
# - rustc writes /cargo and /syncmax instead of the real folders;
# - Flutter runs from a drive letter that stands for the repo (subst), so
#   the address of its generated plugin file is file:///S:/app/...
set -euo pipefail
cd "$(dirname "$0")/.."
export MSYS_NO_PATHCONV=1

DRIVE="${SYNCMAX_BUILD_DRIVE:-S:}"
REPO=$(cygpath -w "$PWD")
CARGO=$(cygpath -w "${CARGO_HOME:-$HOME/.cargo}")
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
OUT="lab/.work/syncmax-$VERSION-arm64.apk"
# Never write over the copy of a version that is already out.
if git rev-parse -q --verify "v$VERSION^{commit}" >/dev/null &&
  { [ "$(git rev-parse "v$VERSION^{commit}")" != "$(git rev-parse HEAD)" ] ||
    [ -n "$(git status --porcelain)" ]; }; then
  OUT="lab/.work/syncmax-$VERSION-test-arm64.apk"
fi

if [ -e "$DRIVE/" ]; then
  echo "drive $DRIVE is in use: set SYNCMAX_BUILD_DRIVE to a free letter" >&2
  exit 1
fi
subst "$DRIVE" "$REPO"
trap 'cd /c; subst "$DRIVE" /D' EXIT

# Cargokit adds its own flags to these. They are split by the 0x1f byte,
# so a folder name with a space is safe.
sep=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$CARGO=/cargo${sep}--remap-path-prefix=$REPO=/syncmax${sep}--remap-path-prefix=$DRIVE\\=/syncmax/"

# Every library in here gets packed. An old x86_64 one adds 17 MB, and an
# old arm64 one hides a failed Rust build: 0.2.8 shipped 0.2.7's core.
rm -rf app/build/syncmax_bridge/jniLibs/release

# Kotlin's incremental build fails when the project (S:) and the plugins'
# sources in the pub cache (C:) are on different drives.
(cd "$DRIVE/app" && flutter build apk --release --target-platform android-arm64 \
  --android-project-arg=kotlin.incremental=false)

mkdir -p lab/.work
cp app/build/app/outputs/flutter-apk/app-release.apk "$OUT"
libs=$(unzip -l "$OUT" | grep -c libsyncmax_bridge.so)
if [ "$libs" != 1 ]; then
  echo "expected one libsyncmax_bridge.so in the APK, found $libs" >&2
  exit 1
fi
python -I scripts/scan_apk.py "$OUT"
stat -c '%s bytes' "$OUT"
sha256sum "$OUT"
