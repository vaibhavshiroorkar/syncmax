# Pending work

Open tasks, decisions and follow-ups. Finished items move to the Unreleased
section of [CHANGELOG.md](CHANGELOG.md). Milestones are defined in
[plans/syncmax-plan.md](plans/syncmax-plan.md).

## Waiting on the user

1. **Confirm the license** (MPL-2.0 proposed, D9 in DECISIONS.md).
2. **Public or private**: the repo is private for now. Make it public at
   Preview 1?
3. **Test devices**: which Android phone (and iPhone, if any) to use from M1.
4. **M1 spikes (a), (c)** each need something from you; the M1 section
   below says exactly what.
5. **Tray menu check (M4 step 6), about 30 seconds**: run
   `app\build\windows\x64\runner\Release\syncmax.exe`, right-click the
   Syncmax tray icon (it may sit under the ^ overflow), check the two
   items, click Quit, and check the icon goes away.
6. **M4 setup-time check**: a non-technical tester sets up phone and PC
   sync in under 3 minutes (the M4 goal in plans/syncmax-plan.md). Needs a
   tester, a real Android phone and your OK to install a debug build on
   it. Also the first check of the camera QR scan and of a real phone's
   SAF provider.

## M4: Windows tray app and Android app (in progress)

Plan: [plans/m4-apps.md](plans/m4-apps.md). Done when: a PC and an Android
emulator pair by QR and sync a folder both ways from the apps, with the
tests passing. M3 (cloud peer) waits on storage logins and does not block
M4.

- [x] 1. Plan; steps into PENDING.
- [x] 2. `syncmax-daemon` crate out of the CLI; stop handle, folder opener.
- [x] 3. Pairing both ways (`syncmax/pair/2`).
- [x] 4. `syncmax-app` API; loopback test of two app instances.
- [x] 5. Flutter app in `app/` with the bridge; Windows build; checks.
- [x] 6. Windows tray app (`app/lib/src/tray.dart`). V, 2026-12-15, the
      release build run with a temp `SYNCMAX_HOME`: the tray icon shows
      with the tooltip "Syncmax: not syncing" (UI Automation lists it);
      the close button hides the window and the process keeps running
      (no window handle, still responding); a left click on the icon
      brings the window back (screenshots). **Waiting on the user**: the
      right-click menu ("Open Syncmax", "Quit Syncmax (stops syncing)")
      and that Quit ends the process. Claude's desktop access to Explorer
      allows left clicks only, so it cannot open the menu.
- [x] 7. SafFs on Android. The rules (no replace, undo a changed name,
      stage and put back, safe prune) are in Rust, `crates/fs/src/saf/`,
      over single provider calls (`SafOps`); the Kotlin `SafBridge` makes
      those calls, and `app/rust/src/android/` joins the two over JNI.
      V: the conformance suite passes 12 of 12 on the AVD
      `syncmax_spike_api34` through real SAF (5.4 s, debug build,
      2026-12-15, logcat), and on a fake provider in `cargo test`. The
      staging gap is fixed: a failed last move puts the file back
      (regression tests failed first on the draft logic). Found on the
      emulator: MediaProvider refuses to set mtimes on SAF files, so
      `Fs::keeps_mtime()` is false there and a received file is re-hashed
      once by the next scan (A: cost not measured).
      Left for step 8: a shared App per home, so the WorkManager job and
      the UI use one daemon.
- [x] 8. Android app (`app/android/`, `app/rust/src/android/`): folders
      from the SAF picker, kept as persistable grants; pairing by QR
      (camera, image or paste); the daemon runs while the app is open;
      WorkManager jobs call Rust over JNI with no Flutter engine (every
      15 minutes with a network, and "sync now", expedited on Android 12+;
      budget 8 minutes). One `App` per home per process
      (`app/rust/src/shared.rs`), so the UI and a job share the daemon.
      V: by the step 9 run. A: the camera scan (no real camera on the
      emulator).
- [x] 9. End to end, `app/e2e/run.sh` (V, passed 2026-12-15 14:35, log in
      `lab/.work/e2e-run.log`): the Windows debug app and the API 34
      emulator pair by the QR image in 2 s; a file goes PC to phone at
      once and phone to PC in 30 s (the rescan; SAF has no watcher); with
      the UI's daemon stopped a phone file stays put for 40 s, then a
      WorkManager job syncs it in 2.1 s and logs "synced". Runs 1 to 5
      failed on the script (adb quoting, a shared build entry point, the
      PC half leaving before the job confirmed, a periodic job left from
      an earlier install); fixed in run.sh. App fix found here:
      `sync_once` now says "went away" instead of "no paired device
      answered" when a peer answered and left.
- [ ] 10. Docs. Done: D17 with the end-to-end facts; ARCHITECTURE
      (Android row); SECURITY (rows 16 to 18); HANDBOOK (where it stands,
      layout); app/README (e2e); the tester check is waiting (item 6
      above). Left: read the M4 docs over once as a whole, then close M4
      in the plan and here.

State at the 2026-12-15 handoff (after steps 8 and 9): everything above is
committed and pushed. The test AVD `syncmax_spike_api34` (port 5560) is
stopped. Follow-ups found in M4:
- `.syncmax/stage` leftovers after a crash are never moved back or
  wiped (A: rare; a crash between the two SAF calls of a move).
- Measure the one extra hash per received file on SAF (D17 why 5).
- A file made on the phone waits up to 30 s for the rescan while the app
  is open; a SAF content observer could cut that (U: whether
  externalstorage notifies on tree changes).

## M2: core engine, desktop to desktop (done, gaps below)

Plan: [plans/m2-core-engine.md](plans/m2-core-engine.md). Done when: two
instances on this PC sync over iroh, pass all six bench scenarios with the
ARCHITECTURE targets met (or the gaps recorded), and the simulator runs many
seeds without breaking a never-lose-data rule. Windows only; Android joins
in M4 (D14).

- [x] 1. Workspace, `syncmax-types`, `syncmax-chunker`.
- [x] 2. `syncmax-fs`: Fs trait, safe write, names, marker, MemFs with audit.
- [x] 3. `syncmax-index`: SQLite schema.
- [x] 4. `sim`: harness, faults, invariants I1 to I5, scripted rule tests.
- [x] 5. `syncmax-engine`: scan, exchange, resolve, executor, history, guard.
- [x] 6. `syncmax-crypto`, `syncmax-net`: keys, pairing, iroh transport.
- [x] 7. `syncmax-cli` and daemon, watcher, end-to-end test.
- [x] 8. Bench adapter and UDP proxy; run six scenarios; compare targets.
- [x] 9. Long simulator run; DECISIONS D15 and the other docs.

M2 gaps against its "done when" (2026-12-14):

- [ ] **First sync is 14.2 s, target 10.4 s** (bench scenario 1, full
      dataset, `lab/results/2026-12-14-syncmax.md`). Scanning takes 0.58 s,
      so about 13.6 s go to fetching and applying on b. Next step: time the
      receive side per stage (fetch round trips, chunk writes, fsync, index
      commits). The plan's risk table names per-file fsync as a suspect (A).
- [ ] **Million simulator seeds**: 20,000 ran (978 s, 12 threads). A
      million takes about 14 hours here. Next step: an overnight run in
      the background, or split across days by seed range.
- [ ] **Bench proxy misses traffic after a reconnect** (D16): iroh
      sometimes reaches b directly. Next step: find out how to keep every
      path on the proxy (holepunching off, or b's real address hidden).

## CLI and daemon follow-ups (suggestions, not started)

- A control channel to a running daemon (a local socket or named pipe).
  Today `pair`, `scan` and `history` take the home lock, so the daemon must
  be stopped first, and there is no command to approve changes the
  mass-change guard holds (rule 5): `status` shows them, nothing lets them
  through. Needed before the app (M4).
- Make the reconnect backoff cap a setting: 2 s suits the bench and a LAN,
  but a laptop away from home would dial every 2 s.
- `pair listen` needs a concrete listen IP in `config.json`; with
  `0.0.0.0` it cannot print an address to dial. Discovery on the LAN
  (iroh's mDNS lookup) would remove the need.

## M1: spikes

Each spike ends with a measured result written into DECISIONS.md. Spikes (b)
and (d) are done (D11, D13; see CHANGELOG); (c) has its local part done.
Spike (e) moved to M7 (D14). Neither (a) nor (c) blocks M2: M2 runs two
instances on one machine, and (c) matters from M3.

- [ ] (a) iroh: direct-connection rate between home Wi-Fi and mobile data,
      20 attempts; relay fallback works.
      **Waiting on the user** for: a second computer (any OS) that can join the
      phone's mobile hotspot, so one end sits behind the carrier's NAT; and an
      OK to use n0's free public relays for the test (our own Oracle relay
      needs an Oracle account, D10). Next step once given: build a small
      `spikes/iroh` dial-and-report binary for both machines.
- [ ] (c) OpenDAL: write and list packs on R2 (free tier), WebDAV, Google Drive
      and OneDrive. Note rate limits.
      **Waiting on the user** for test-only credentials, put in a gitignored
      `.env` (never pasted in chat): R2 bucket, access key id and secret
      (Cloudflare asks for a payment method to turn R2 on even on the free
      tier, A); a WebDAV account (Nextcloud, Koofr or a NAS); Google Drive and
      OneDrive OAuth apps (free, in Google Cloud console and Azure app
      registrations) with a refresh token each. The local part is done (D12):
      `spikes/storage` passes against rclone's WebDAV and S3 servers, and runs
      against the real ones with only env vars changed (see its README).
## M7: Apple platforms (later, D14)

- [ ] Spike (e), moved from M1 (D14): iOS File Provider extension with the
      Rust core linked; peak memory, built on a GitHub macOS runner.
      **Built**: `spikes/ios_fileprovider` (Rust core with a C interface and a
      `memprobe` binary; XcodeGen spec for a host app and a replicated File
      Provider extension that calls the core) and the manual workflow
      `.github/workflows/ios-spike.yml`.
      **Verified** on Windows only: Rust tests, clippy and fmt, and clippy
      for `aarch64-apple-ios` and `aarch64-apple-ios-sim`
      (`scripts/ci_local.sh`). The Swift code, the Xcode build and the
      footprint test have not run yet.
      **Waiting on the user**: the Actions allowance. Job times in the
      private repos `readmax` and `startup` add up to about 3,500 weighted
      minutes since 2026-12-01 (A: from the jobs API, Windows at 2x; the
      billing API needs a `user` token scope that gh does not have). That is
      past the 2,000 free minutes of GitHub Free (A: docs, and a third-party
      report says the allowance became $12 of usage in October 2026). One
      run is about 8 macOS minutes, 80 weighted (A), capped at 15 (150).
      Next step once the user OKs a run: `gh workflow run ios-spike.yml`,
      fix what fails, write `lab/results/` and a decision entry.
      Change from the brief: the job pins `macos-26`, which is what
      `macos-latest` points to today (V, runner-images README), so a later
      image change does not alter the numbers.

## Open design questions

- **GC lease without create-only writes** (for M3, from D12): rclone's WebDAV
  server let a second create-only write replace the first, so two devices
  could both hold `leases/gc.lease`. Options to weigh: per-device lease files
  plus a read-back check after a wait, as restic does with lock files (A);
  or probe the target at setup and allow GC only on targets that pass. Needs
  a simulator test before it touches the GC rules (never-lose-data).

## Repo hygiene (suggestions, not started)

- Add `.gitattributes` with `*.sh text eol=lf` and `.githooks/* text eol=lf`:
  git warns it will check out `scripts/ci_local.sh`, `.githooks/pre-push`,
  `spikes/storage/run-local.sh` and cargokit's scripts in `spikes/frb_hello`
  with CRLF endings on this machine (`core.autocrlf` is true), which breaks
  bash. The pre-push hook fails on a fresh clone until this lands. Needs your
  OK, since it changes how git treats files.

## Chunker follow-ups (suggestions, not started)

- Trim the worst-case edit cost at 32 KiB (196 KB, near the 200 KB target):
  try FastCDC normalization level 2 and max = 2 x avg in `spikes/chunker`.
- Seed the FastCDC gear table from the folder key (`with_level_and_seed`), so
  chunk boundaries cannot fingerprint a known file. Measure the speed cost.
- Measure chunk-and-hash speed on a real Android phone: run the
  `spikes/frb_hello` test on it (needs the phone from item 3, USB debugging
  on). The emulator result (1,322 MiB/s) runs on the desktop CPU.

## UI follow-ups (suggestions, not started)

- Check what D4's "would change if" names and D13 did not cover: a system
  tray icon on Windows (and macOS, Linux) and a long-running background
  service on Android, both from a Flutter app with the Rust core.

## Bench follow-ups (suggestions, not started)

- Diagnose Syncthing's slow times (192 s first sync, 92 s reconnect): try the
  default file watcher, a single connection per device, and Defender exclusions.
  Until then its times are marked assumed in research/hands-on.md.
- Add a network-shaping option (latency, loss) so times reflect real links.
- Repeat each run 3 times and report the median; today each number is one run.
- Add FreeFileSync and croc adapters if they prove scriptable.
- Add a Syncmax adapter in M2.

## Later milestones

M2 to M9 as listed in the plan. Break each into tasks here when it starts.
