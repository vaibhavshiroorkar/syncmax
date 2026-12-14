# Syncmax: notes for Claude

Start at [docs/HANDBOOK.md](docs/HANDBOOK.md). Open work: [docs/PENDING.md](docs/PENDING.md).

## Rules for this repo

- Every claim in docs carries a label: V (verified, say how), A (assumed),
  U (unknown). Do not upgrade A to V without a check.
- Bench numbers come only from `lab/results/`. Quote the run date with any number.
- The never-lose-data rules in docs/ARCHITECTURE.md are the product's core
  promise. Any engine change that touches them needs a simulator test first.

## How-tos and quirks (Windows dev machine)

- winget puts `syncthing`, `rclone` and `croc` in
  `%LOCALAPPDATA%\Microsoft\WinGet\Links`, but Unison only in its package folder.
  Before running the bench from Git Bash:
  `export PATH="$PATH:$LOCALAPPDATA/Microsoft/WinGet/Links:$LOCALAPPDATA/Microsoft/WinGet/Packages/bcpierce00.unison_Microsoft.Winget.Source_8wekyb3d8bbwe/unison-2.54.0-windows-x86_64/bin"`
- Syncthing's `POST /rest/db/scan` blocks until the scan ends (over 30 s for
  2,000 new files here). Call it from a thread and poll `/rest/db/status`.
- Syncthing 2.x runs two processes per instance. Stop it with
  `POST /rest/system/shutdown`, or `taskkill /T` on the parent.
- A full bench run takes several minutes; run it in the background and read
  `lab/.work/full-run.log`.
- adb, the NDK and the emulator live in `%LOCALAPPDATA%\Android\Sdk`; adb is
  not on PATH: `$LOCALAPPDATA/Android/Sdk/platform-tools/adb.exe` in Git Bash.
- When a measurement samples offsets in a file, add seeded jitter. Even
  spacing in a power-of-two file lines up with block sizes and biases the
  result (chunker spike, 2026-12-14).
