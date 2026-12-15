# M4 build plan: Windows tray app and Android app

Milestone M4 of [syncmax-plan.md](syncmax-plan.md). Open items live in
[../PENDING.md](../PENDING.md); this file holds the plan and its deviations.
Labels: V verified (say how), A assumed, U unknown.

## Goal

A Windows PC and an Android phone keep one folder the same, set up and run
from the Syncmax apps, not the command line. The PC runs a tray app that
hosts the sync daemon. The phone picks its folder through the Storage
Access Framework (SAF) and syncs in WorkManager windows. The two pair by
scanning a QR code that the PC shows.

## Non-goals for M4

- iOS and macOS (M7, D14). Linux desktop builds are not tested.
- The cloud peer (M3). Both devices must be online together to sync.
- Relays and internet discovery: n0's public relays need the user's OK
  (PENDING, spike a). Phone and PC must share a network.
- A real phone. Tests run on the AVD `syncmax_spike_api34`; a real phone
  needs the user's OK and is PENDING item 3.
- Google Play. The APK is sideloaded; the Play fee is not needed yet.
- Files on demand, the DocumentsProvider, quick send, the share sheet (M5,
  M6), the Conflicts view and history UI beyond a list (later).
- SAF providers other than the phone's own storage
  (`com.android.externalstorage.documents`). Others (an SD card adapter,
  Drive) are refused with a message: their move and rename rules are U.
- A Windows installer, autostart at login and signed builds.
- Android battery measurement with Battery Historian (moved to a later
  milestone; listed in PENDING).

## How success is measured

| Check | Target | How |
|---|---|---|
| Pair by QR | The phone app reads the QR the PC app shows and both save the peer | E2E script: the PC app renders the QR to PNG; the phone app decodes it with its scanner (from an image on the emulator, the camera on a real phone) |
| Phone to PC | A file made on the phone appears on the PC | E2E script, emulator and Windows app |
| PC to phone | A file made on the PC appears in the phone's SAF folder | same |
| Background | A change syncs through a WorkManager job, with the app's UI closed | same, the "sync now" job |
| Android limits | No `dataSync` foreground service at all; one job runs at most 8 minutes, under WorkManager's 10-minute limit | code review and a test of the job budget |
| Never lose data on SAF | The Fs rules hold on SAF: temp then move, never replace, history first | one Fs conformance suite, run on StdFs and MemFs in `cargo test` and on SafFs on the emulator |
| Tests | `scripts/ci_local.sh` passes, plus `flutter analyze` and the app's unit tests | ci_local.sh runs them |
| Setup time | A non-technical tester sets up phone and PC sync in under 3 minutes | **waits on a real tester and a real phone** |

## Design choices made here

Each one goes into [../DECISIONS.md](../DECISIONS.md) D17 once built.

1. **A daemon library.** The daemon, config, pairing and status code moves
   from `syncmax-cli` into a new crate `syncmax-daemon`. The CLI and the app
   both use it. The daemon takes a stop signal and a folder opener, so the
   app can stop it and can give Android folders a SAF file system.
2. **One app crate.** `syncmax-app` (in `crates/app`) is the API the UI
   calls: set up the device, add folders, start and stop the daemon, pair,
   read status, sync once. It holds no UI code and is tested with
   `cargo test`. A thin flutter_rust_bridge crate in `app/rust` exposes it
   to Dart, so the Dart code never touches disk or network.
3. **The daemon runs inside the app.** On Windows the tray app starts it
   at launch and stops it at Quit; closing the window hides it to the
   tray. On Android it runs while the app is on screen.
4. **Android background sync is a WorkManager job that calls Rust through
   JNI**, with no Flutter engine: a periodic job (every 15 minutes, the
   minimum, when a network is up) and an expedited "sync now" job. Each
   runs the daemon until every folder is idle and caught up with its
   peers, or 8 minutes pass. No foreground service, so Android 15's 6-hour
   `dataSync` cap never applies.
5. **SAF through a Rust `Fs` that calls Kotlin over JNI.** The engine
   sees SAF folders through the same `Fs` trait. A Kotlin `SafBridge`
   does the DocumentsContract calls; reads and writes go through file
   descriptors that Rust owns. SAF has no rename that refuses to replace,
   so `rename_noreplace` checks, then moves (the provider refuses a move
   onto an existing name (A, to check on the emulator)), then renames in
   the target folder, where the provider picks a new name instead of
   replacing. A user file never passes through `.syncmax/tmp/`, which is
   wiped at start.
6. **The phone dials, the PC listens.** The phone wakes in short windows
   and may sit behind NAT (the emulator always does), so it never asks to
   be dialed: in pairing it sends no address.
7. **Pairing both ways (`syncmax/pair/2`).** In M2 the device showing the
   code always received the folder. Now the code says whether its device
   gives a folder or takes one. The PC shows the code; the phone scans it.
   "Share a PC folder with the phone" is the main path.
8. **The QR holds the same text as the M2 code**, plus the mode. The text
   can also be pasted, for a phone without a camera or for tests.

## Main risks

| Risk | Effect | Mitigation |
|---|---|---|
| SAF has no atomic no-replace rename; providers differ (U) | A user file replaced, or a name mangled | Only the phone's own storage provider; conformance suite on the emulator; the engine treats Android names as Windows names (rule 7) |
| SAF calls are slow (A: a query costs about a millisecond) | Slow first sync on the phone | Fast path for the external storage provider, whose document ids are paths (A); measure and record |
| Emulator NAT: the PC cannot reach the emulator | No PC-side dial | Choice 6: the phone always dials |
| The PC's LAN address changes | The phone cannot find the PC | Recorded; LAN discovery is a PENDING follow-up |
| Windows Firewall blocks inbound UDP from a real phone | Phone cannot connect | Emulator traffic stays on the host (A); first-run note in the app; real phone test waits on the user |
| Cross-compiling rusqlite, ring and blake3 for Android through cargokit | Build fails | Spike (d) built blake3 this way (V, D13); fix once and note it in CLAUDE.md |
| Rust toolchain files vanish from `~/.cargo/bin` (twice, cause U) | Builds stop | Repair steps in CLAUDE.md |

## Steps

Each step ends with its tests passing and a commit; tick it here and in
PENDING.

- [x] 1. This plan; steps into PENDING.
- [x] 2. `syncmax-daemon`: move daemon, config, pairing and status out of
      the CLI; a stop handle and a folder opener; the CLI end-to-end test
      still passes.
- [x] 3. Pairing both ways (`syncmax/pair/2`): the code carries the mode;
      loopback tests for give and take.
- [x] 4. `syncmax-app`: the app API and a fixed listen port; loopback test:
      two app instances pair and sync a file each way.
- [x] 5. Flutter app in `app/` with the bridge; builds on Windows; Dart
      unit tests; `ci_local.sh` covers the new crates and `flutter analyze`.
- [x] 6. Windows tray app: tray icon and menu, close to tray, folder
      picker, status list, pairing screen with the QR.
- [x] 7. SafFs: the Fs conformance suite in `syncmax-fs`; Kotlin
      `SafBridge` and the Rust JNI `Fs`; the suite passes on the emulator.
- [x] 8. Android app: SAF folder picker, QR scan (camera, image, paste),
      daemon while on screen, WorkManager jobs through JNI.
- [x] 9. End to end: the Windows app and the emulator pair by QR and sync
      a file each way, once through a WorkManager job; script in
      `app/e2e/`.
- [x] 10. Docs: DECISIONS D17, ARCHITECTURE, SECURITY, HANDBOOK, CHANGELOG;
      the 3-minute tester check listed as waiting.

## Outcome (2026-12-15)

M4's done-when is met on the emulator: the Windows app and the AVD
`syncmax_spike_api34` pair by QR and sync a file both ways, once through
a WorkManager job (V: `app/e2e/run.sh` passed at 14:35). Two checks wait
on the user (PENDING items 5 and 6): the tray's right-click menu, and the
3-minute setup by a non-technical tester on a real phone. Not covered: the
camera scan, a real phone's SAF provider, two machines on a real network.
