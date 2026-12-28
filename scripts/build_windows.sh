#!/usr/bin/env bash
# Build the Windows app for a GitHub release, without this PC's folders in
# it, and scan it. Writes lab/.work/syncmax-<version>-windows-x64.zip, or
# ...-test-windows-x64.zip if that version is out and this is not its
# commit. "windows" in the name is what the app's update check looks for
# (app/lib/src/updates.dart).
#
# Why the drive letter and the flags: see build_apk.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
export MSYS_NO_PATHCONV=1

DRIVE="${SYNCMAX_BUILD_DRIVE:-S:}"
REPO=$(cygpath -w "$PWD")
CARGO=$(cygpath -w "${CARGO_HOME:-$HOME/.cargo}")
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
NAME="syncmax-$VERSION-windows-x64"
# Never write over the copy of a version that is already out.
if git rev-parse -q --verify "v$VERSION^{commit}" >/dev/null &&
  { [ "$(git rev-parse "v$VERSION^{commit}")" != "$(git rev-parse HEAD)" ] ||
    [ -n "$(git status --porcelain)" ]; }; then
  NAME="syncmax-$VERSION-test-windows-x64"
fi

# A fresh PC has no Visual C++ runtime, and the app does not start without
# it. Microsoft lets an app carry these files next to it.
CRT=$(ls -d "/c/Program Files"*/"Microsoft Visual Studio"/*/*/VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT |
  sort -t/ -k10,10V | tail -1)
for dll in msvcp140 vcruntime140 vcruntime140_1; do
  [ -f "$CRT/$dll.dll" ] || { echo "no $dll.dll in $CRT" >&2; exit 1; }
done

if [ -e "$DRIVE/" ]; then
  echo "drive $DRIVE is in use: set SYNCMAX_BUILD_DRIVE to a free letter" >&2
  exit 1
fi
subst "$DRIVE" "$REPO"
trap 'rm -f app/build/.last_build_id; cd /c; subst "$DRIVE" /D' EXIT

sep=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$CARGO=/cargo${sep}--remap-path-prefix=$REPO=/syncmax${sep}--remap-path-prefix=$DRIVE\\=/syncmax/"

# CMake remembers the folder it was set up in and refuses another one (S:
# after C:). An old library must not hide a failed Rust build either.
# Flutter deletes files that only its last build lists. Under C: names those
# are the files this build writes under S:, and the other way round after.
# flutter_assets may hold the last debug build's kernel_blob.bin, which
# Flutter copies into a release too: 90 MB, with paths of this PC in it.
rm -rf app/build/windows app/build/.last_build_id app/build/flutter_assets
(cd "$DRIVE/app" && flutter build windows --release)

BUILT=app/build/windows/x64/runner/Release
[ -f "$BUILT/syncmax_bridge.dll" ] || { echo "no syncmax_bridge.dll in $BUILT" >&2; exit 1; }
STAGE="lab/.work/$NAME"
rm -rf "$STAGE" "$STAGE.zip"
mkdir -p "$STAGE/Syncmax"
cp -r "$BUILT/." "$STAGE/Syncmax/"
cp "$CRT"/{msvcp140,vcruntime140,vcruntime140_1}.dll LICENSE "$STAGE/Syncmax/"
python -I - "$STAGE" <<'EOF'
import shutil
import sys

shutil.make_archive(sys.argv[1], "zip", sys.argv[1], "Syncmax")
EOF
rm -rf "$STAGE"

python -I scripts/scan_apk.py "$STAGE.zip"
stat -c '%s bytes' "$STAGE.zip"
sha256sum "$STAGE.zip"
