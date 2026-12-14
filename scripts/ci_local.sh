#!/usr/bin/env bash
# Local checks to run before every push (the pre-push hook calls this).
# The only GitHub workflow, ios-spike, needs macOS; its Rust code is
# type-checked here for the iOS targets, and the rest runs only on GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n== %s\n' "$*"; }

step "lab: ruff check and pytest"
(cd lab && uv run --locked ruff check . && uv run --locked pytest -q)

step "workspace: fmt, clippy, test"
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked --quiet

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
