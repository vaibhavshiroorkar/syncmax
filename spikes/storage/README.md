# Spike M1 (c): storage

Runs the cloud peer's basic workload through Apache OpenDAL: write 8 MiB
packs, list them, read them back, write small change-log entries, and check
the behaviours the engine relies on (create-only writes, NotFound on a missing
object). Throwaway code; the real storage layer will live in the core crate.

Each backend NAME is configured by env vars: `SPIKE_NAME_SCHEME` (an OpenDAL
scheme: `s3`, `webdav`, `gdrive`, `onedrive`, `fs`) and `SPIKE_NAME_<OPTION>`
for each OpenDAL option, for example `SPIKE_R2_BUCKET`. Keep real credentials
in the gitignored `.env`, never in chat or in git. The run works in a fresh
`syncmax-spike-<time>/` folder under the configured root and deletes the packs
and logs it wrote; on WebDAV the empty run folder stays.

Run against local stand-ins (rclone's WebDAV and S3 servers on loopback, and
the local disk), from the repo root in Git Bash with rclone on PATH:

```bash
spikes/storage/run-local.sh lab/results/YYYY-MM-DD-storage-local YYYY-MM-DD "where it ran"
```

Run against real backends once their env vars are set:

```bash
set -a; source .env; set +a
cargo run --release --manifest-path spikes/storage/Cargo.toml -- lab/results/YYYY-MM-DD-storage-cloud YYYY-MM-DD "where it ran" r2 gdrive onedrive
```

Test:

```bash
cargo test --manifest-path spikes/storage/Cargo.toml
```
