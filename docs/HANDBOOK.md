# Syncmax handbook

The entry point. What the project is, how its parts fit, where things live and
how to run and release it. Other docs hold the details; this one links to them.

## What Syncmax is

A planned open-source app that does three jobs in one, on Windows, macOS,
Linux, Android and iOS:

1. Keep folders the same on all your devices.
2. Send a file to any device in one tap.
3. Make the phone and the computer feel like one system.

Devices sync directly. Any storage you already have (Drive, OneDrive, Dropbox,
S3, a NAS) can join as an encrypted "cloud peer", so devices never need to be
online together and the storage never sees your files.

**Where it stands** (2026-12-16): research, the bench and the plan are
done (v0.1.0). M2 built the Rust core: the sync engine, iroh networking,
the `syncmax` command and its daemon, with the simulator checking the
never-lose-data rules (D15). Its first sync now meets the bench target
(5.9 s median against 10.4 s, D19). M4 built the apps: a Windows tray app and an
Android app that pair by QR and sync a folder, the phone through SAF and
WorkManager jobs (D17). That is verified on the Android emulator; a real
phone and a tester check wait on the user. M3 added the cloud peer
(D18, D20): any storage that can list, get, put and delete holds
encrypted packs and signed logs, so two devices never online together
still sync; verified on a disk folder and rclone's WebDAV and S3
servers, with real providers waiting on test logins. Since 2026-12-19
the app shows each folder's history (restore a version) and open
conflicts (pick the side to keep), which Preview 1 needs (D23), and a
files list per folder that opens files in their app or shows them in
Explorer (D24); Explorer and the Files app stay the file browser. What is
verified and what waits is in [PENDING.md](PENDING.md).

V, D27. Set direction in a folder's Settings on each device. For a
photo backup, choose Send only on the phone. Choose Receive only on
the PC and turn on Keep files deleted elsewhere. Try a spare folder
first. A switch back to Two-way shares local changes and applies pending
deletions.

With the daemon stopped, `syncmax folder direction [MODE] [--folder NAME]`
shows or sets the mode. Use `two-way`, `send-only`, `receive-only` or
`backup` (receive only with deletion protection). The commands to make devices agree
are `syncmax folder push-mine --confirm` and
`syncmax folder undo-local --confirm`. Both accept `--folder NAME`.
Start sync again to transfer changes.

V, D28. To stop syncing junk or build output, open a folder's Settings
and add patterns under Ignored files, in .gitignore syntax
(`node_modules/`, `*.tmp`, `/build`). Each device has its own list.
Ignored files stay where they are, and a pattern change deletes nothing
anywhere. Renaming a file to an ignored name still deletes the old name
elsewhere (into history), as in git.
`syncmax folder ignore [add|remove PATTERN | defaults on|off]` does the
same from the CLI, with the daemon stopped.

V, D29. To keep a folder off mobile data, metered networks or battery,
open its Settings and use Network and power. A phone waits for Wi-Fi by
default. A waiting folder says why on its card and resumes on its own;
Sync now runs it once anyway. With the daemon stopped,
`syncmax folder rules [RULE on|off]... [--folder NAME]` shows or sets
`no-mobile-data`, `no-metered` and `only-charging`.

V, D30. Open Settings on a folder card and scroll to Folder. Shared
with lists the other devices and their latest contact. Rename changes
the label here. Remove from this device stops sync and keeps the files.
Pair again to rejoin the share. Other devices keep their settings.

V, D60. History opens on Activity: what was added, changed, renamed,
moved, deleted, restored or paired, with the device and time. Each device
keeps its own log in the folder's index, for 90 days. Old versions are on
the second tab.

V, D61. Several people can share a folder. Each pairs once, with a code of
their own, with any PC in it. The devices tell each other who is in the
folder and sync directly, so no single PC has to be on. Two phones sync
through a PC.

V, D62. Settings, Folder lists who shares the folder. Remove takes a device
out on every device that hears of it; it keeps its files. Not possible with
a cloud store on the folder.

V, D31. Settings, History sets how long this device keeps replaced
and deleted versions (30 days by default) and an optional size limit.
Empty history removes them all here; the files stay. With the daemon
stopped, `syncmax history keep [DAYS|forever] [--max-mb N|none]` and
`syncmax history empty --confirm` do the same.

V, D32. The gear on the home screen opens the app's Settings: rename
this device, copy its ID, pick a theme, or reset. Leave all folders
and Erase this device keep the files in every folder. Erase removes
only Syncmax's own entries from the home (`ERASED` in
`crates/app/src/device.rs`).

V, D33. On Windows, Settings, Startup and tray starts Syncmax at
sign-in (a `Syncmax` value in the user's Run key), optionally with no
window, and chooses whether the close button keeps syncing in the tray
or quits.

V, D34. A folder's Files page has Add files: pick files and Syncmax
copies them into the directory shown. A taken name gets a number
(`photo (2).jpg`); nothing is ever replaced. On a phone it first asks
where from: Camera, Gallery or Files (D43).

On a PC you can also drag files and folders from Explorer onto the Files
page or a folder card (V, D46). They are copied; the originals stay.

V, D55. On a PC the Files page shows the folders as a tree on the left, if
the window is at least 900 px wide. Click a name to go there, or the arrow
to look inside. With the keyboard, Right opens a folder and Left closes it.

V, D52. New folder makes a folder in the one shown: a button on a PC, and in
the Add sheet on a phone. Your other devices get it too, also while it is
empty (D57).
Rename and "Move to..." are in the menu of a file or folder. Pick several
items to move them together. A file that is not on this device must be
downloaded first. A taken name gets a number, like `photo (2).jpg` (D58).

V, D47. A file's or folder's menu on the Files page has two ways to get
rid of it:

- **Delete everywhere** removes it from all your devices. Each device that
  had it keeps a copy in History (30 days by default). Restore it there.
- **Remove from this device** frees its space here only. It stays listed
  with a cloud, and a tap downloads it again. Another device that has the
  file must be connected, with Syncmax 0.2.17 or later: Syncmax asks it
  first, so the last copy never goes.

V, D35. On Android, share files from the gallery or any app to
Syncmax, then choose a folder: they are copied in as Add files does.

V, D36. Settings, About shows the version, what is new in it and the
licenses. Once a day Syncmax asks GitHub for the latest release and tells
on the home screen if it is newer and has a file for this device. It
installs nothing. The switch is in About.

V, D37. Settings, Notifications has a switch per kind of news: a new
conflict, a folder that stopped, many changes held back, a new folder in
sync. They show only while Syncmax is not in front. Settings, Help makes
a diagnostic report with no names, paths or keys in it, to attach to a
bug report. The log itself (`logs/syncmax.log` in the home) does hold
names: do not post it.

V, D39. The Files page shows thumbnails of photos and videos. Press the
tiles button for a grid, or the order's name to sort by name, newest,
largest or type. Search looks through the folder and its subfolders:
every word you type must be somewhere in the path, in any order. On a
tile, a long press (right click on a PC) opens the menu.

V, D40. Photos, text and Markdown open inside Syncmax. Pinch, double tap
or turn the mouse wheel to zoom; swipe or use the arrow keys for the next
photo; tap to hide the bar. Other files open in their own app. For a
photo or text too, use Open in another app; on a phone there is Share.
The (i) button shows the details: name, folder, type, size, the last change
and the device it was made on, and a photo's size in pixels.

V, D38. If other devices would delete or replace many files at once (over
1,000, or over 25% of a folder and at least 50), the folder's card says
"Waiting for approval". Review changes lists the files; Let them through
applies them. The versions replaced or deleted go to History.

Use `syncmax folder devices --folder Docs` to list devices. With the
daemon stopped, use `syncmax folder rename Work --folder Docs` or
`syncmax folder remove --confirm --folder Work`. You can omit
`--folder NAME` when there is only one folder.

## Read in this order

| Doc | What it holds |
|---|---|
| [plans/syncmax-plan.md](plans/syncmax-plan.md) | Goal, users, how Syncmax beats each competitor, milestones, risks |
| [research/landscape.md](research/landscape.md) | About 55 existing apps in 10 kinds, and the gaps they leave |
| [research/hands-on.md](research/hands-on.md) | What happened when we ran Syncthing, rclone and Unison |
| [ARCHITECTURE.md](ARCHITECTURE.md) | How Syncmax works: modules, data model, cloud peer, platforms |
| [DECISIONS.md](DECISIONS.md) | Every major choice, the options compared, and why |
| [SECURITY.md](SECURITY.md) | Threat model and countermeasures |
| [DESIGN.md](DESIGN.md) | The look Syncmax shares with Readmax and NoteMax: colors, type, shapes, icons |
| [PENDING.md](PENDING.md) | Open work and questions |
| [CHANGELOG.md](CHANGELOG.md) | Finished work by version |

## How the parts fit

The app's core is a Rust workspace (`crates/` and `sim/`), built through
milestone M2 ([plans/m2-core-engine.md](plans/m2-core-engine.md)). Next to
it sit the bench in `lab/` and throwaway M1 spikes in `spikes/`. The full
planned layout is in [ARCHITECTURE.md](ARCHITECTURE.md), "Modules".

```
syncmax/
  README.md, CLAUDE.md
  docs/              the documents above
  Cargo.toml         the Rust workspace (spikes are excluded)
  crates/
    types/           ids, version vectors, entries, UTC time parts
    chunker/         FastCDC with keyed BLAKE3 ids, chunk-list splices
    fs/              Fs trait, safe writes, name rules, MemFs for the simulator,
                     SafFs (Android SAF rules over single provider calls)
    index/           per-folder SQLite index
    engine/          sans-IO sync engine: frames in, frames out
    crypto/          device and folder keys, signed device records, SPAKE2 pairing
    store/           cloud peer: Store trait, MemStore, OpenDAL; packs, logs, GC, snapshots
    net/             iroh endpoint (relays off), framed links, pairing over a link
    daemon/          the daemon, home config, pairing, status files; used by the CLI and the app
    cli/             the `syncmax` command over `daemon`; end-to-end test in tests/
    app/             what the app calls: setup, folders, daemon in-process, pairing, status,
                     history, conflicts, the files list, pausing
  sim/               deterministic simulator, invariants and rule tests
  app/               Flutter app (Windows tray, Android) over crates/app; see app/README.md
    rust/            the flutter_rust_bridge crate (a workspace member); src/android/ is JNI
    android/         Kotlin: SafBridge (SAF calls), WorkManager jobs, the host channel
    e2e/             run.sh: Windows app and Android emulator pair by QR and sync;
                     rules.sh: network and power rules on the emulator (D29)
  lab/
    syncbench/       bench harness (Python, stdlib only)
      tree.py        seeded test data, snapshots, recovery search
      proxy.py       loopback TCP proxy that counts bytes
      scenarios.py   the six scenarios and their checks
      tools/         one adapter per tool under test
    tests/           unit tests for the harness
    results/         committed bench and spike results (JSON and Markdown)
    .work/           scratch data, ignored by git
  spikes/            M1 experiments in Rust, one crate each, not app code
    chunker/         spike (b): FastCDC and BLAKE3 chunk sizes
    storage/         spike (c): OpenDAL packs and logs on WebDAV, S3 and more
    frb_hello/       spike (d): Flutter app calling Rust on Windows and Android
    ios_fileprovider/ spike (e): iOS File Provider extension with Rust linked
  site/              the website: home page and documentation (plans/website.md)
  scripts/ci_local.sh  every local check; the pre-push hook runs it
  scripts/build_apk.sh  the release APK, without this PC's folders in it
  scripts/build_windows.sh  the same for the Windows zip
  scripts/check_apk.py  opens that APK on the emulator, as an update
  scripts/check_start.py  opens the Windows app twice, for one window (D53)
  scripts/rust_licenses.py  the Rust crates' licenses for the app
  scripts/cloud_real.sh  the cloud end-to-end test against real providers (.env)
  .githooks/         git hooks (enable once per clone, see "Run and test")
  .github/workflows/ ios-spike.yml, manual, on a macOS runner
                     site.yml, publishes site/ with each release or by hand
```

Each spike's README says how to run and test it.

## Run and test

One command each, from the repo root in PowerShell:

```powershell
cd lab; uv run python -m syncbench
```

```powershell
cd lab; uv run pytest; uv run ruff check .
```

Workspace tests, including the scripted rule tests and 40 simulator seeds:

```powershell
cargo test --workspace
```

The `syncmax` command (the daemon is `syncmax run`; `--help` lists the rest):

```powershell
cargo run --release -p syncmax-cli -- --help
```

A folder can also sync through a cloud store (M3): `fs`, `webdav`, `s3`,
`gdrive` or `onedrive`, with OpenDAL's options; a value written `$VAR` is
read from the environment when the daemon starts, so secrets stay in
`.env`:

```powershell
cargo run --release -p syncmax-cli -- cloud add backup fs --opt root=D:\syncmax-store
```

A folder can be paused on one device (D25): nothing goes in or out
until it is resumed. With the daemon stopped:
`cargo run --release -p syncmax-cli -- folder pause --folder docs`, and
`folder resume` to undo it. The app does the same without a restart.

New folders made in the app go in `Documents\Syncmax\<name>` on a PC
(D26; `<home>\Syncmax` if OneDrive or Dropbox syncs Documents), and the
phone's folder picker opens at `Documents/Syncmax`. The rule is
`syncmax_daemon::places::default_parent()`; later features that put
files on the PC should use it too.

Its end-to-end tests (`crates/cli/tests/cloud.rs`) also run against
`rclone serve webdav` and `rclone serve s3` on loopback when rclone is
installed, and skip those with a message when it is not.

A wider simulator run (release build; prints failed seeds and exits 1 on any):

```powershell
cargo run --release -p syncmax-sim -- --seeds 2000
```

Add `--app-ops` to mix in the app's user actions (restore a kept version,
resolve a conflict, D23). It settles once halfway so there is history to
act on, and prints how many actions ran and how many were refused.

Before every push, run all local checks (lab tests and ruff, fmt, clippy
and tests for the workspace and each spike crate). The pre-push hook runs the same
script once enabled with `git config core.hooksPath .githooks`:

```powershell
bash scripts/ci_local.sh
```

The `ios-spike` workflow is manual because macOS minutes
counted 10x against the free allowance while the repo was private. The repo
is public since 2026-12-17, and GitHub's standard runners are free for
public repos (A: GitHub's billing docs; check the job's billing before
relying on it). See
[../spikes/ios_fileprovider/README.md](../spikes/ios_fileprovider/README.md).

The bench needs Syncthing, rclone and Unison on PATH. See
[../CLAUDE.md](../CLAUDE.md) for the PATH line and other quirks.

## Release

Semantic versions; `0.x` until the first real delivery. To end a stage: rename
the Unreleased section of [CHANGELOG.md](CHANGELOG.md) to the version and date,
set the same version in `lab/pyproject.toml` (then run `uv lock` in `lab/`;
the pre-push check refuses a stale `uv.lock`), in the Rust workspace's
`Cargo.toml` and in `app/pubspec.yaml` (raise its build number), commit, and
tag `vX.Y.Z`. Push the commit and the tag to
[vaibhavshiroorkar/syncmax](https://github.com/vaibhavshiroorkar/syncmax)
(public since 2026-12-17, MIT).

App builds are release assets in the same repo (D22). Obtainium and phones
fetch them without a token. For each version with an app build:

1. Build and scan the APK: `bash scripts/build_apk.sh` (Flutter and cargo
   on PATH). It writes `lab/.work/syncmax-X.Y.Z-arm64.apk`, with this PC's
   folders kept out and `libsyncmax_bridge.so` for `arm64-v8a` only, and
   prints its size and SHA-256.
2. Open it on the test emulator as an update of the last release:
   `python -I scripts/check_apk.py NEW.apk --from PREVIOUS.apk` (start the
   AVD first, see CLAUDE.md). Publish nothing unless it passes: 0.2.8 went
   out unopened and never got past its logo.
3. Publish nothing unless `build_apk.sh` exits 0. Its scan
   (`scripts/scan_apk.py`) fails on any key, token, password, private
   address or path under this PC's home folder. Read its review list too
   (other local paths, URL hosts).
4. Build and scan the Windows app: `bash scripts/build_windows.sh`. It
   writes `lab/.work/syncmax-X.Y.Z-windows-x64.zip`. Unzip it and
   run `python -I scripts/check_start.py syncmax.exe`: it opens the app with
   an empty home, then once more (D53). Then copy the zip to
   `syncmax-windows-x64.zip` and the APK to `syncmax-android-arm64.apk`:
   the README and the site link to those names (D42, D54).
5. Publish both on the version's tag, as a normal release marked latest
   (Obtainium skips prereleases and drafts):
   `gh release create vX.Y.Z syncmax-android-arm64.apk syncmax-windows-x64.zip --repo vaibhavshiroorkar/syncmax --title "Syncmax X.Y.Z" --notes-file notes.md --latest`.
   The notes hold the install facts (file name, size, SHA-256, package
   name, minimum Android version and ABI, the signing key, how to
   install), then the version's CHANGELOG entry and a link to the source
   at the tag.
6. Publishing the release also publishes `site/` from `main`. See that the
   `site` workflow ends green (plans/website.md).

The old releases repo,
`vaibhavshiroorkar/syncmax-releases`,
held v0.2.0 and v0.2.1 (the same APKs as here, same SHA-256). It was
archived and then deleted on 2026-12-17 at the user's request, so its
old download links fail (V: HTTP 404). Every build lives here now.

The app icon's sources are in `app/icon/` (a white S on a black tile, drawn
like Readmax's R); `bash scripts/make_icons.sh` makes every size.

## Mistakes log

| Date | What went wrong | How it was caught | Cost | Fix |
|---|---|---|---|---|
| 2026-12-14 | The bench hashed the expected tree between a change and the timed window; the Syncmax daemon synced in that gap, so a 4 KiB edit showed 138 bytes | The number was too small to be true | One full bench rerun | Tools that sync on their own are marked `live`, and their window opens before the change (D16); test `lab/tests/test_timed_window.py` |
| 2026-12-14 | Unison not on PATH after its winget install; the bench crashed after Syncthing and rclone had run, and their results were lost because the report was written only at the end | First smoke run | One rerun | Bench checks every tool before starting and writes results after each tool. PATH line in CLAUDE.md |
| 2026-12-14 | Syncthing's scan API blocks until the scan ends; on the full dataset the call timed out and crashed the run | First and second full runs | Two reruns, about 15 minutes | Scans run in a thread; an API timeout counts as "busy". Noted in CLAUDE.md |
| 2026-12-14 | Chunker spike spread edits evenly over a 64 MiB file; every offset sat 32 bytes before a 128 KiB boundary, so the fixed-block baseline always paid two blocks | Reading the first results: the same number at every offset | One rerun, minutes | Seeded offset inside each slot, with a regression test. Rule in CLAUDE.md |
| 2026-12-14 | Clippy ran piped into `tail` and chained with `&&` before `git commit`; the pipe hid clippy's exit code and a lint failure was committed | Next clippy run | One fix commit | `ci_local.sh` runs with `pipefail`. Rule in CLAUDE.md |
| 2026-12-14 | Resolving a concurrent pair to `merge(L, R)` let two different pairs reach the same version vector with different content, so devices never converged | Simulator seed 1 (I1) | An hour of tracing | Resolutions that pick content bump the vector (plan choice 4) |
| 2026-12-14 | The fetch queue kept chunk ids marked pending after a peer dropped or the folder vanished mid-transfer; those files never finished | Simulator seeds 144, 228 and the crash-at-every-step test | Two debugging rounds | Pending set rebuilt from the queue and open requests on every poll |
| 2026-12-14 | The simulator called `disconnected` outside its crash handling; a crash there restarted the device later, mid-settle, and left a link down | Simulator seeds 1382, 1717 | One debugging round | `set_link` restarts a crashed device at once; regression test with both seeds |
| 2026-12-14 | Unison's unresolved conflict in scenario 5 made scenario 6 fail too, so one weakness was counted twice | Reading the smoke results | Minutes | Harness resolves leftover conflicts by hand, untimed, after scenario 5 |
| 2026-12-14 | A peer's late "missing" answer for an old version set aside the newer need at the same path; once the world settled no index batch came to clear it, so 5 of 18,000 seeds never converged | Simulator seeds 2000 to 19999 (I1) | One replay round | Set-aside keyed by version and list hash; retry from another peer. Regression tests with the five seeds and a scripted case |
| 2026-12-16 | The M2 plan blamed per-file fsync for the slow first sync. Measured, fsync was 0.9 s of b's 9.3 s busy; the executor re-decided every queued need on every poll and the case-twin query scanned the table, 2.5 s | Stage timers on the receiving device before any change | None: the measurement came first, as the plan asked | Index and no re-deciding while job slots are full (D19); test that the query uses the index |
| 2026-12-25 | 0.2.8 was published with 0.2.7's Rust core and never got past its logo. The Rust toolchain was replaced during the build (by what: U), so cargo failed; cargokit's Windows launcher returned 0 anyway, and Gradle packed the last good library | The user's phone | A broken release for about two hours or more | The launcher passes the failure on, `build_apk.sh` deletes the old library first, and `check_apk.py` opens each APK before it is published |
