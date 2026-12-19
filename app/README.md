# Syncmax app (Windows and Android)

The Flutter app (M4, [../docs/plans/m4-apps.md](../docs/plans/m4-apps.md)).
The UI never touches disk or network: it calls `syncmax-app`
(`../crates/app`) through flutter_rust_bridge. The bridge crate is
`rust/` (a member of the root Cargo workspace); `lib/src/rust/` is
generated from it.

```
lib/main.dart           start-up: open the home, tray on Windows, pick a page
lib/src/host.dart       what differs per OS: home folder, folder picker, background jobs
lib/src/controller.dart app state for the UI; folder status wording
lib/src/tray.dart       Windows notification-area icon and menu
lib/src/words.dart      sizes, times and history reasons in words
lib/src/ui/             setup, home (folders), pair a phone (QR), join with a code,
                        a folder's history and conflicts (D23);
                        theme.dart is the family look (docs/DESIGN.md)
rust/src/api/app.rs     everything Dart may call
integration_test/       pc_app_test.dart: the PC app end to end on Windows;
                        e2e_pc_test.dart, e2e_phone_test.dart: the halves of e2e/run.sh
android/app/src/main/kotlin/  SafBridge (SAF calls), Native (JNI), SyncJobs
                        (WorkManager), MainActivity (the host channel, debug self-test)
rust/src/android/       JNI: JNI_OnLoad, SafOps over SafBridge, the folder opener,
                        exports Kotlin calls (selftest, syncOnce)
e2e/                    run.sh (PC and emulator end to end), grant.sh (SAF grant + self-test)
```

Flutter is in `C:\Users\vaibh\dev\flutter`, not on PATH. In Git Bash:

```bash
export PATH="$HOME/.cargo/bin:/c/Users/vaibh/dev/flutter/bin:$PATH"
cd app
```

Run on Windows, and the checks:

```bash
flutter run -d windows
flutter analyze && flutter test
flutter test integration_test/pc_app_test.dart -d windows
```

The integration test listens on port 45170, like the app: quit a running
Syncmax first. The app and the `syncmax` command share the home
`%APPDATA%\syncmax` (or `SYNCMAX_HOME`), so only one runs at a time.

After changing `rust/src/api/`, regenerate the bindings. FRB runs
`cargo expand`, which needs `RUSTC_BOOTSTRAP=1` on a stable toolchain:

```bash
RUSTC_BOOTSTRAP=1 flutter_rust_bridge_codegen generate
```

End to end with the Android emulator (M4 step 9): start the AVD
`syncmax_spike_api34` on port 5560 (see `../CLAUDE.md`), quit any running
Syncmax, then run in the background (10 to 20 minutes, logs in
`../lab/.work/e2e/`):

```bash
bash e2e/run.sh
```

It builds both apps, grants the phone app `/sdcard/SyncmaxTest` through
the real folder picker (and runs the SAF self-test there), pairs the two
by the QR image, and checks a file each way, the last one through a
WorkManager job with the phone's UI daemon stopped.
