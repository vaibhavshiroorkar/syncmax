#!/usr/bin/env bash
# Local checks to run before every push (the pre-push hook calls this).
# The only GitHub workflow, ios-spike, needs macOS; its Rust code is
# type-checked here for the iOS targets, and the rest runs only on GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
# Git exports GIT_DIR and the like to hooks; in a worktree GIT_DIR is an
# absolute path. Flutter's tool runs git in its own SDK folder to read its
# version, so under the pre-push hook it read this repo instead: it failed
# with "0.0.0-unknown" and wrote this repo's commit into the SDK's
# bin/cache/flutter.version.json (2026-12-16). Nothing here needs them.
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)

step() { printf '\n== %s\n' "$*"; }

step "lab: ruff check, ruff format --check and pytest"
(cd lab && uv run --locked ruff check . && uv run --locked ruff format --check . && uv run --locked pytest -q)

step "workspace: fmt, clippy, test"
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked --quiet

step "app: the license list covers every Rust crate"
python scripts/rust_licenses.py --check

step "app: flutter analyze and unit tests"
# Flutter is not on PATH on the dev machine (CLAUDE.md); fall back to its
# install folder there, and fail loudly if neither exists.
FLUTTER=$(command -v flutter || true)
if [ -z "$FLUTTER" ] && [ -x "$HOME/dev/flutter/bin/flutter" ]; then
  FLUTTER="$HOME/dev/flutter/bin/flutter"
fi
if [ -z "$FLUTTER" ]; then
  echo "flutter not found: put Flutter's bin folder on PATH" >&2
  exit 1
fi
(cd app && "$FLUTTER" analyze && "$FLUTTER" test)

step "app/rust: clippy for Android (the JNI code is Android-only)"
# The C code in rusqlite, ring and blake3 needs the NDK's clang for this
# target. Fail loudly if the NDK is not where CLAUDE.md says.
NDK_BIN="${LOCALAPPDATA:-}/Android/Sdk/ndk/30.0.16248370/toolchains/llvm/prebuilt/windows-x86_64/bin"
if [ ! -d "$NDK_BIN" ]; then
  echo "Android NDK 30.0.16248370 not found at $NDK_BIN" >&2
  exit 1
fi
CC_x86_64_linux_android="$NDK_BIN/x86_64-linux-android24-clang.cmd" \
AR_x86_64_linux_android="$NDK_BIN/llvm-ar.exe" \
  cargo clippy -p syncmax_bridge --locked --target x86_64-linux-android -- -D warnings

for crate in spikes/chunker spikes/storage spikes/frb_hello/rust spikes/ios_fileprovider/core; do
  step "$crate: fmt, clippy, test"
  cargo fmt --manifest-path "$crate/Cargo.toml" --check
  cargo clippy --manifest-path "$crate/Cargo.toml" --locked --all-targets -- -D warnings
  cargo test --manifest-path "$crate/Cargo.toml" --locked --quiet
done

step "spikes/ios_fileprovider/core: clippy for iOS device and simulator"
for target in aarch64-apple-ios aarch64-apple-ios-sim; do
  if ! rustup target list --installed | grep -qx "$target"; then
    echo "missing Rust target $target: run 'rustup target add $target'" >&2
    exit 1
  fi
  # blake3 compiles NEON C code for aarch64, which needs Apple's clang.
  # CARGO_FEATURE_PURE makes its build script skip that, so the Rust code
  # can be checked without a Mac. CI builds the real thing.
  CARGO_FEATURE_PURE=1 cargo clippy --manifest-path spikes/ios_fileprovider/core/Cargo.toml \
    --locked --target "$target" --all-targets -- -D warnings
done

step "all local checks passed"
