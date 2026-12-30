<img src="app/icon/icon-256.png" width="96" alt="Syncmax icon: a white S on a black tile">

# Syncmax

Syncmax is a peer-to-peer file sync app built with Rust, Flutter and iroh.
Pair two devices, choose a folder and recover earlier versions when files change.

[Website](https://syncmax.shiroorkar.com/) | [Documentation](https://syncmax.shiroorkar.com/help/)

## Download

- **Windows 10 or 11 (64-bit):** [syncmax-windows-x64.zip](https://github.com/vaibhavshiroorkar/syncmax/releases/latest/download/syncmax-windows-x64.zip).
  Unzip it anywhere and open `syncmax.exe` in the `Syncmax` folder. The app is
  not signed yet, so Windows may warn you: choose More info, then Run anyway.
- **Android 7 or later (64-bit phone):** [syncmax-android-arm64.apk](https://github.com/vaibhavshiroorkar/syncmax/releases/latest/download/syncmax-android-arm64.apk).
  Open it on the phone. If Android asks, allow installs from your browser.

Both apps are in development. Pairing works on an Android emulator. Real phone checks are [still open](docs/PENDING.md).
The [handbook](docs/HANDBOOK.md) covers direct sync and encrypted storage.

## Try two devices on one computer

With the Rust toolchain installed, run the [end-to-end test](crates/cli/tests/e2e.rs) from the repo root.

```sh
cargo test --locked -p syncmax-cli --test e2e two_homes_pair_and_sync_on_loopback
```

It pairs two local devices using temporary folders. It syncs an edit, deletes a file and checks the other device's history.
Then it takes one device offline and checks that it catches up when it reconnects.
The test also restores the deleted file.

## Try it

Build once, then run each device with its own home folder:

```powershell
cargo build --release -p syncmax-cli
```

```powershell
target\release\syncmax --help
```

The help lists the steps: `init`, `folder add`, `pair listen` on the new
device, `pair dial` on the old one, then `run` on both.

## Run the bench

The `lab/` folder holds a harness that runs Syncmax and existing sync tools
(Syncthing, rclone bisync, Unison) through the same six scenarios and counts
every byte they send. Needs [uv](https://docs.astral.sh/uv/), the three tools
on PATH (`winget install Syncthing.Syncthing Rclone.Rclone bcpierce00.unison`)
and a release build of Syncmax (`cargo build --release -p syncmax-cli`).

```powershell
cd lab; uv run python -m syncbench
```

Add `--quick` for a one-minute smoke run on a small dataset, and
`--tools syncmax --label syncmax` to run one tool without overwriting the
day's results for the others.

## Test

```powershell
bash scripts/ci_local.sh
```

It runs the lab tests and ruff, and fmt, clippy and tests for the Rust
workspace (with 40 simulator seeds and a two-daemon end-to-end test) and
for each spike.
