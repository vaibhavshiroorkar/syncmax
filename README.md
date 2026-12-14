# Syncmax

One app to keep files the same on every device, send a file to any device in
one tap, and make a phone and a computer feel like one system. Works with no
cloud, or with storage you already have, end-to-end encrypted.

**Status**: research and plan done (v0.1.0). No app code yet. Start with
[docs/HANDBOOK.md](docs/HANDBOOK.md).

## Run the bench

The `lab/` folder holds a harness that runs existing sync tools (Syncthing,
rclone bisync, Unison) through the same six scenarios and counts every byte
they send. Needs [uv](https://docs.astral.sh/uv/) and the three tools on PATH
(`winget install Syncthing.Syncthing Rclone.Rclone bcpierce00.unison`).

```powershell
cd lab; uv run python -m syncbench
```

Add `--quick` for a one-minute smoke run on a small dataset.

## Test

```powershell
bash scripts/ci_local.sh
```

It runs the lab tests and ruff, and fmt, clippy and tests for each spike.
