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
lib/src/ui/             setup, home (folders), pair a phone (QR), join with a code
rust/src/api/app.rs     everything Dart may call
integration_test/       pc_app_test.dart: the PC app end to end on Windows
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
