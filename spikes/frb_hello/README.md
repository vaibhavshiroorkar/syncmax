# Spike M1 (d): Flutter app calling Rust

The flutter_rust_bridge 2.13.0 quickstart template plus three Rust calls that
answer the questions behind D4: what a sync call across the bridge costs
(`add_one` with `u64`, which Dart sees as `BigInt`, and `add_one_u32`), and
whether heavy Rust work (`chunk_bench`: the D11 chunker over 64 MiB) runs
without blocking the Dart event loop. Throwaway code, not the app.

Needs Flutter (installed at `C:\Users\vaibh\dev\flutter`, not on PATH) and
`flutter_rust_bridge_codegen` 2.13.0 (`cargo install`). In Git Bash:

```bash
export PATH="/c/Users/vaibh/dev/flutter/bin:$PATH"
cd spikes/frb_hello
```

After changing `rust/src/api/`, regenerate the bindings:

```bash
flutter_rust_bridge_codegen generate
```

Test (profile mode, so the Rust code is built with `--release`); each test
prints a `SPIKE_RESULT` line:

```bash
flutter drive --profile -d windows --driver=test_driver/integration_test.dart --target=integration_test/simple_test.dart
flutter drive --profile -d <emulator or phone id> --driver=test_driver/integration_test.dart --target=integration_test/simple_test.dart
```

`android/app/build.gradle.kts` pins NDK 30.0.16248370, the one installed:
Gradle could not install Flutter's default NDK 28.2 on this machine.
