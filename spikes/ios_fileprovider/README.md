# Spike M1 (e): Rust core in an iOS File Provider extension

Builds a minimal iOS File Provider extension (`NSFileProviderReplicatedExtension`)
with a Rust static library linked in. It also measures the Rust core's memory
footprint in the iOS simulator. Throwaway code: the real extension will live
in `platform/apple` (see docs/ARCHITECTURE.md).

- `core/`: the Rust part. The library chunks a file with FastCDC at the D11
  sizes (8/32/128 KiB) and hashes each chunk with keyed BLAKE3, reading
  through a buffer of one maximum chunk. It exports two C functions,
  `spike_chunk_file` and `spike_footprint_peak`. The `memprobe` binary runs
  one workload per process and prints the process footprint
  (`task_info(TASK_VM_INFO)`, the kernel's lifetime peak).
- `app/`: an XcodeGen spec (`project.yml`). It defines a host app and the
  extension, which calls the Rust code when a file is created or changed.
  The `.xcodeproj` is generated in CI and not committed.

It needs macOS and Xcode, so it runs on GitHub: the manual workflow
`.github/workflows/ios-spike.yml`. Start it with:

```powershell
gh workflow run ios-spike.yml
```

Read the numbers from the log lines that start with `SPIKE_RESULT`:

```powershell
gh run view --log | Select-String SPIKE_RESULT
```

The Rust tests and an iOS type-check run on Windows with
`scripts/ci_local.sh`. The footprint test only runs on Apple platforms, so it
runs in CI.

Limits of the measurement:

- A simulator process is a macOS process with the iOS libraries loaded, so
  its footprint is a hint for an iPhone, not proof (A).
- `memprobe` measures the Rust work in its own small process. A real
  extension also pays for Foundation, FileProvider and Swift, which this
  spike does not measure. That needs the extension running on a device (M7).
