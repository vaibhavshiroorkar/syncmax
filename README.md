<img src="app/icon/icon-256.png" width="96" alt="Syncmax icon: a white S on a black tile">

# Syncmax

One app to keep files the same on every device, send a file to any device in
one tap, and make a phone and a computer feel like one system. Works with no
cloud, or with storage you already have, end-to-end encrypted.

**Status**: milestone M2 (core engine, desktop to desktop) is built, with
three gaps open in [docs/PENDING.md](docs/PENDING.md). Two devices on one
Windows PC pair and sync a folder over iroh from the command line. No app UI
yet. Start with [docs/HANDBOOK.md](docs/HANDBOOK.md).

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
