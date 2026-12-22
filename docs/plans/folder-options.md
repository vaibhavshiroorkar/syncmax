# Folder options: live sync, direction, and what else a folder needs

The user asked for an auto sync option, so a folder syncs live, and a sync
direction option (2026-12-19), and asked what else to plan. This plan
lists what exists, designs those two, and proposes the rest in order.
Steps 1 to 3 and the network and power rules of step 4 are built (V,
D25, D27, D28, D29 and D30 tests).

Labels: V verified (how), A assumed, U unknown.

## What exists (V, read in the code on 2026-12-19)

- **Windows syncs live already.** Each folder has a file watcher (`watch`
  in `crates/daemon/src/daemon.rs`), with a rescan every 30 s as a backup
  (`RESCAN` in `crates/daemon/src/folder.rs`).
- **Android syncs live only while the app is on screen.** SAF has no file
  watcher, so the folder rescans every 30 s. When the app leaves the
  screen it runs one sync, then a WorkManager job runs about every
  15 minutes (D17, `app/lib/main.dart`). The home screen has "Sync now".
- **A folder has no settings.** `folder::Spec` holds the device, folder,
  name, path, index and key, and nothing about direction, pausing,
  ignores or networks.
- **History keeps 30 days**, fixed (`DEFAULT_RETENTION` in
  `crates/engine/src/lib.rs`). False, found 2026-12-22: nothing called
  the prune, so history was never removed. D31 fixed it.
- **Pairing's `Mode::Gives` and `Mode::Takes`** (`crates/net/src/pair.rs`)
  say which side offers the folder when two devices pair. They are not
  a sync direction.
- **The app has no** remove-folder, rename, start-at-login or
  notification code (V: no match for these in `app/lib`).

## Part 1: Auto sync (asked for)

A setting per folder, on each device:

| Choice | What it does |
|---|---|
| Live (default) | Syncs as soon as a file changes. Windows: as now. Android: live while the app is open; in the background, when the OS runs the job |
| Paused | Nothing goes in or out for this folder. "Sync now" runs it once |

Plus "Pause all" in the tray menu and the app bar.

**Android, live in the background**: an opt-in foreground service with a
lasting notification, rescanning every 30 s. It costs battery, and
Android 15 limits `dataSync` foreground services to about 6 hours a day
(A: from Android's behavior-change notes; check before building). Off by
default. It could come later, since WorkManager already covers the
background.

Not offered for now: a schedule ("every 2 hours"). A: few people ask for
it; add it if they do.

No engine rule changes: a paused folder stops its thread's scans and
links, as a stopped folder does today.

## Part 2: Sync direction (asked for)

A setting per folder, per device:

| Choice | Changes made here | Changes from others |
|---|---|---|
| Two-way (default) | Go out | Come in |
| Send only | Go out | Not applied here; the folder shows how many it skipped |
| Receive only | Stay here, marked "changed here, not sent" | Come in |

Each one-way choice has a button that makes the devices agree again:

- **Send only**: "Make the others match this device". The others' replaced
  files go to their history first (rule 2), so nothing is lost.
- **Receive only**: "Undo my changes here". Local edits go to history
  once the group's version is available.

A third option goes with Receive only: **Keep files deleted elsewhere**.
When another device deletes a file, this device keeps its copy. Example:
phone photos back up to the PC, and the phone can then delete them to
free space. A: this is the most common reason people want one-way sync.

Engine work, which touches the never-lose-data rules, so simulator tests
come first (repo rule):

1. The index marks entries that changed here but were not sent.
2. A one-way device does not announce, or append to the cloud log, what
   it must not send. It does not apply what it must not take.
3. A receive-only device that edited a file the group also changed keeps
   its edit in history before taking the group's version. Same for
   "Undo my changes here".
4. The cloud peer stays two-way. The settings live on the devices.

V, D27 simulator tests. Switching back to Two-way releases local edits
as new versions and reconsiders skipped changes. The normal conflict
rules apply. See [D27](../DECISIONS.md) for Undo while offline.

## Part 3: more a folder needs (suggested; the user picks)

From the plan's "Flexible" row and ARCHITECTURE's "Rules the user sets",
none of them built (V: grep, 2026-12-19):

| # | Option | Why | Size (A) |
|---|---|---|---|
| 3a | Ignore patterns per folder (`node_modules`, `*.tmp`) | Stop syncing junk and build output | M, engine and simulator. Built, D28 |
| 3b | Network and power rules: Wi-Fi only, not on metered data, only while charging | Phone data and battery; ARCHITECTURE promises them | S to M. Built, D29 |
| 3c | History settings: keep for N days, a disk budget, "empty history" | 30 days is fixed today; already a Preview 1 follow-up | S. Built, D31 |
| 3d | Folder management: remove from this device (files stay), rename, list the devices that share it | Manage a local share | M. Built, D30 |

Start with Windows, notifications and bandwidth limits apply to the
whole app, so they moved to [app-settings.md](app-settings.md) (G4, G5,
G6).

Selective sync (choosing subfolders) is left for M6, where placeholder
files do the same job better.

## Proposed order

Each step gets its own session, after the files-list session ends. Steps
1 to 3 edit the folder card in `app/lib/src/ui/home_page.dart`, so they
run one at a time, not side by side.

1. **Folder settings sheet** on each folder card (DESIGN: tools live in
   bottom sheets), with auto sync and pause, and "Pause all" (Part 1).
   No engine rule changes.
2. **Direction**: send only, receive only, keep files deleted elsewhere
   (Part 2). Simulator tests first.
3. **Ignore patterns** (3a). Simulator tests first.
4. **Network and power rules, history settings, folder management**
   (3b, 3c, 3d), in the order the user picks.

Scope: all four steps go into Preview 1 (0.3), with the files list per
folder (the user's call, 2026-12-19).
