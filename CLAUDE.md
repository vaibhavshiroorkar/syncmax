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
- Flutter lives in `C:\Users\vaibh\dev\flutter`, not on PATH (analytics off).
  In Git Bash: `export PATH="/c/Users/vaibh/dev/flutter/bin:$PATH"`.
- flutter_rust_bridge codegen runs `cargo expand`, which needs nightly
  flags: run it as `RUSTC_BOOTSTRAP=1 flutter_rust_bridge_codegen generate`
  in `app/`. If an api module was renamed or removed, empty
  `app/rust/src/frb_generated.rs` first, or the expand fails to compile.
- tray_manager 0.9 and window_manager 0.7 moved to a "native" API
  (`TrayIcon.create()`, `WindowManager.instance.getCurrent()`); most
  examples online show the old one, now in their `legacy.dart`.
- Run Flutter spike tests with `flutter drive --profile`: `flutter test` has
  no profile mode, and in debug mode cargokit builds the Rust code unoptimized.
- Gradle cannot install Flutter's pinned NDK here ("Package ndk not found"
  from the Android CLI); pin `ndkVersion = "30.0.16248370"` in
  `android/app/build.gradle.kts`.
- Git Bash rewrites Unix paths in `adb shell` arguments (`/sdcard` becomes
  `C:/Program Files/Git/sdcard`). Run `export MSYS_NO_PATHCONV=1` first.
- SAF self-test on the AVD (debug APK only): `adb shell am start -n
  dev.syncmax.syncmax/.MainActivity --ez syncmax.selftest true --es
  syncmax.selftest.start primary:SyncmaxTest` (make `/sdcard/SyncmaxTest`
  first), tap "Use this folder" and "Allow" (`adb shell input tap`; find
  them with `uiautomator dump`), then `adb logcat -s syncmax`.
- A release APK packs every library in cargokit's output, also an old
  one, so `build_apk.sh` empties `app/build/syncmax_bridge/jniLibs/release`
  first. Keep the last line of `run_build_tool.cmd` when updating
  cargokit: without it a failed Rust build passes (0.2.8, 2026-12-25).
- To install a release APK on the AVD by hand, add `--abi arm64-v8a`:
  without it Android picks x86_64, which has no `libflutter.so`, and the
  app dies on start. Flutter turns animations off with
  `transition_animation_scale` 0, not `animator_duration_scale`.
- `flutter build apk --debug` takes about 10 minutes from cold here
  (cargokit builds the Rust core per ABI); run it in the background.
- `emulator-5554` (AVD Medium_Phone_API_37.0) is not ours; leave it alone.
  For tests, start AVD `syncmax_spike_api34` headless on port 5560 and stop
  it with `adb -s emulator-5560 emu kill`.
- When a measurement samples offsets in a file, add seeded jitter. Even
  spacing in a power-of-two file lines up with block sizes and biases the
  result (chunker spike, 2026-12-14).
- Never chain `git commit` after a check piped into `head` or `tail`: the
  pipe hides the check's exit code (clippy failure committed, 2026-12-14).
- Run the bench for one tool with `--label <tool>`, or it overwrites the
  day's results for every tool (`lab/results/<date>.md`).
- Syncmax bench bytes: compare the proxy's count with "the tool itself
  counted". iroh can skip the proxy after a reconnect (D16).
- `flutter build windows` fails in a worktree under `.claude/worktrees/`:
  cargokit's build paths pass 260 characters (MASM A1009 "line too long",
  then LNK1104 even from a `subst` drive, since cargo resolves it back).
  Build the Windows app in the main checkout. To check only the icon, run
  `rc.exe` on `app/windows/runner/Runner.rc` with the SDK's `um` and
  `shared` include folders. In Git Bash, `subst Q: /D` needs
  `MSYS_NO_PATHCONV=1`, or `/D` turns into a path.
- In a worktree under `.claude/worktrees/`, cargo looks past an excluded
  crate to the main checkout's `Cargo.toml`. Each spike crate has its own
  `[workspace]` table for that; a new standalone crate needs one too.
- `ci_local.sh` unsets git's repo variables (`GIT_DIR` and others) that
  hooks export; without that, Flutter under the pre-push hook in a
  worktree read this repo as its SDK. If Flutter ever says
  "0.0.0-unknown", delete its `bin/cache/flutter.version.json` and run
  `flutter --version` to rebuild it.
- CLI tests pick ports with `free_port()` / `free_tcp_port()` in
  `crates/cli/tests/common/mod.rs`, which never repeat a port in one
  run. Bind-port-0-then-close can return one port twice, and parallel
  tests then fail with "bind: Failed to bind sockets" (2026-12-22).
- A build that dies with "memory allocation failed" while programs use
  little: look at the commit charge (`FreeVirtualMemory` of
  `Win32_OperatingSystem`), and at the handle count of `runSW`, the USB
  Wi-Fi service, which leaks (2026-12-24, likely the cause). Only
  Restart clears it; Shut down keeps services alive (Fast Startup).
- Registry writes under HKCU from Claude's own shell can land in a
  private copy. Run the by-hand toast test (`real_toast` in
  `crates/app/src/toast.rs`) from the app's Terminal panel.
- After a crash or forced restart (2026-12-22), files being written can
  come back as all NUL bytes: `git diff` calls a text file "Bin". Check
  modified files and restore or redo them. rustc may then report
  "invalid metadata files": `cargo clean -p syncmax-<crate>` for each
  workspace crate and delete `target/debug/incremental`.
- Run `bash scripts/ci_local.sh` before every push. The pre-push hook calls
  it once a clone runs `git config core.hooksPath .githooks`.
- blake3 builds NEON C code for aarch64 targets, which needs Apple's clang.
  To type-check Rust for iOS on Windows, set `CARGO_FEATURE_PURE=1` for
  `cargo clippy --target aarch64-apple-ios-sim` (ci_local.sh does this).
- The Actions billing API needs a `user` token scope that gh lacks here.
  Estimate usage from the jobs API instead, and treat macOS runs as costly:
  ask the user before starting one.
- If `~/.cargo/bin` loses `rustup.exe` and the cargo-installed tools
  (seen 2026-12-14 and 2026-12-15, cause unknown), run
  `winget install --id Rustlang.Rustup --exact --force` (`winget upgrade`
  says "no upgrade" and does nothing), then reinstall the tools listed in
  `~/.cargo/.crates.toml` with `cargo install --locked name@version`.
  Git Bash here does not have `~/.cargo/bin` on PATH: export it first.
- Two `flutter test` runs at once in `app/` share the generated test entry
  point in `build/`: start the second only once the first prints its test
  name (`app/e2e/run.sh` does this).
- `adb shell` joins its arguments and the device shell splits them again:
  send a command with its own quotes as one string,
  `adb shell "run-as PKG sh -c 'a && b'"`.
- To test Share to Syncmax on the AVD, share from the Files app
  (`am start -a android.intent.action.VIEW -t
  vnd.android.document/directory -d
  content://com.android.externalstorage.documents/document/primary%3APictures`,
  long-press, Share, Syncmax). A share from `adb shell am start` cannot
  grant read access to a MediaStore URI (the app then sees no name and
  no bytes), and API 34's `am` has no `--eua` for several URIs.
  Compare copies with `sha256sum` on the device: `adb shell cat` of a
  binary file changes its line endings.
- Plugins add permissions to the merged manifest: `mobile_scanner` adds
  CAMERA. Read `app/build/app/outputs/logs/manifest-merger-*-report.txt`
  before saying the app has or needs a permission (D41).
- Android's file picker reopens the folder an app used last, so test a
  start folder twice, the second time after picking somewhere else.
- WorkManager jobs survive `adb install -r`; uninstall first when a test
  needs no job of an earlier install to fire.
- The pre-push hook takes about 15 minutes, and GitHub drops the idle SSH
  connection meanwhile: `git push` dies with exit 141 after "all local
  checks passed". Push with keepalives:
  `GIT_SSH_COMMAND="ssh -o ServerAliveInterval=30" git push origin main`.
  Do not edit files while the hook runs: it checks the working tree.
  If the SSH push still dies, push over HTTPS with gh's token:
  `git -c credential.helper= -c credential.helper='!gh auth git-credential' push https://github.com/vaibhavshiroorkar/syncmax.git <branch>`.
