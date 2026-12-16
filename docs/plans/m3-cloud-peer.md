# M3 build plan: the cloud peer

Milestone M3 of [syncmax-plan.md](syncmax-plan.md). Open items live in
[../PENDING.md](../PENDING.md); this file holds the plan and its deviations.
Labels: V verified (say how), A assumed, U unknown.

## Goal

Two devices that are never online together converge through storage the
user already has. The storage holds only encrypted packs of chunks and
signed, encrypted change logs, so it never sees a file name or a byte of
content. Garbage collection frees space without ever deleting a chunk a
device still needs.

## Non-goals for M3

- Real providers. R2, a WebDAV account, Google Drive and OneDrive need
  test logins from the user (PENDING). The code reads them from env vars,
  so the check is one command once the logins exist.
- The membership log, space root key and recovery phrase (ARCHITECTURE,
  "Identity"). M3 trusts the device ids the folder's config already lists,
  as M2 does for direct links.
- Cloud history: deleted and replaced versions stay in local history
  (D15 choice 2). Restoring from the cloud waits for chunked history.
- Quick send's share links (M5) and files on demand from the cloud (M6).
- UI to add a cloud peer in the app. M3 adds it to the daemon and the CLI;
  the tray and phone screens follow later (PENDING).
- Provider rate limits and per-provider quirks beyond what the local
  stand-ins show.

## How success is measured

| Check | Target | How |
|---|---|---|
| Never online together, simulator | All devices converge, by cloud only, with lost writes, stale lists, ignored conditional writes and crashes injected | New simulator mode, many seeds, invariants I1 to I5 unchanged |
| GC safety | No chunk referenced by any device's committed log is ever deleted, with GC on several devices at once and every fault above | New invariant I6, checked after every store operation, across the same seeds |
| GC has teeth | With the safety rules turned off, the simulator finds a lost chunk | A test that expects I6 to fail |
| GC frees space | Packs nobody references are gone after the grace period | Simulator test and a store unit test |
| Real stand-ins | Two daemons, never running at the same time, converge through `rclone serve webdav`, `rclone serve s3` and a local folder | End-to-end test in `crates/cli/tests/` |
| Storage sees nothing | No file name or content appears in any object the store holds | Test that writes known names and contents and searches every stored byte |
| Tests | `scripts/ci_local.sh` passes | the pre-push hook |
| Real providers | The same end-to-end test passes against R2, a WebDAV account, Google Drive and OneDrive | **waits on the user's test logins** |

## Design choices made here

Each goes into [../DECISIONS.md](../DECISIONS.md) once built: the GC rules
as D18, the rest as D20 (D19 went to the first-sync fix).

1. **A new crate, `syncmax-store`** (the name ARCHITECTURE gives). A
   blocking `Store` trait with five calls: list a prefix, get, get a range,
   put, delete. Two implementations: `MemStore` for the simulator, with
   faults injected (lost writes, stale lists, conditional writes ignored,
   crash points), and `OpenDalStore` over OpenDAL 0.60 (D6, D12) for local
   disk, WebDAV, S3 and later Drive and OneDrive. No call relies on a
   conditional write (D12).
2. **The cloud peer is a virtual peer.** Per folder and store, a
   `CloudPeer` speaks the engine's existing frames (hello, index batches,
   lists, chunks), so the engine needs no change. Toward the engine it
   looks like one more device with an id derived from the folder and the
   store. It uploads what the engine announces and serves what the other
   devices wrote. A local SQLite cache per folder and store remembers what
   was read, so a restart does not download the logs again.
3. **Each device writes only its own objects**, as ARCHITECTURE says:
   ```
   syncmax/v1/folders/<folder-id>/
     logs/<device-id>/<n>.seg     change log segments, chained, signed
     packs/<xx>/<random-id>.pack  encrypted chunks plus an encrypted index
     gc/<device-id>.cond          this device's GC condemnations, signed
     leases/<device-id>.lease     advisory GC lease
   ```
4. **Crypto** (D7): a data key derived from the folder key with BLAKE3
   `derive_key`. Each chunk is sealed on its own with XChaCha20-Poly1305
   and its chunk id as associated data, so one chunk can be read with a
   range request. Segments are sealed the same way and then signed with
   the device's Ed25519 key; each names the hash of the one before, so a
   storage that drops or reorders segments is caught.
5. **Packs of about 8 MiB** with random ids. A random id means a new
   upload is always a new object, so it can never be mistaken for one GC
   is about to delete.
6. **GC is safe without mutual exclusion; the lease only saves work.**
   The rules (D18) rest on three bounds: grace G, the writer's commit
   window W and list staleness S, with G > W + 2S. Defaults: G 7 days,
   W 1 day, S 1 hour (A: S for Drive and OneDrive is U until the real
   runs).
7. **The daemon runs one cloud thread per folder and store.** It feeds
   the folder thread frames the way a network link does. Config holds the
   store's OpenDAL scheme and options; an option written `$NAME` is read
   from the environment, so secrets stay in `.env`.

## Risks

| Risk | Effect | Mitigation |
|---|---|---|
| A GC race deletes a live chunk | Data loss, the core promise broken | D18 rules, simulator test first (repo rule), I6 after every store call, a negative test that proves I6 can fail |
| A provider lists far more stale than S | GC could miss a fresh reference | GC aborts unless every device's log chain is complete; S is a setting; real runs measure it (PENDING) |
| Logs grow without bound | Slow first sync of a new device | Segments are compacted into a snapshot once there are many (step 7); measured in the simulator |
| The engine assumes peers answer quickly | A slow store stalls fetches | The cloud thread answers chunk requests as reads finish; the engine already retries "missing" from other peers |
| OpenDAL's blocking use inside the daemon's runtime | Deadlock | The cloud thread owns its own current-thread runtime; no OpenDAL call runs on the daemon's runtime |
| Scope: an L milestone in one push | Half-built steps | Steps below are verified one at a time; a context compaction ends at a step boundary with the state in PENDING |

## Steps

Each step ends with tests passing and a commit. Ticked here and in
PENDING as they land.

- [x] 1. This plan; steps in PENDING.
- [x] 2. GC design settled: D18 written (rules, lease, bounds, the
      proof sketch), before any GC code.
- [x] 3. `syncmax-store` base: `Store` trait, `MemStore` with faults,
      `OpenDalStore`; crypto (sealed chunks, sealed and signed segments);
      pack and segment formats with decode tests, including tampered and
      truncated input.
- [x] 4. `CloudPeer` upload and download (no GC yet): the SQLite cache,
      the frame state machine, read-back after every put. Unit tests with
      an engine on `MemFs` and a `MemStore`.
- [x] 5. Simulator: a cloud in the world, devices that are never online
      together, store faults, crash points. Invariant I6 and the GC
      scenario tests, written to fail until step 6.
- [x] 6. GC: mark from every device's log, condemn, withdraw, delete
      after G; the advisory lease. The step-5 tests pass; the negative
      test fails as it should; a long seed run.
- [x] 7. Log compaction: snapshot after many segments, old segments
      deleted only once the snapshot is visible.
- [x] 8. Daemon and CLI: config, `syncmax cloud add`, a cloud thread per
      folder and store, status. End-to-end test on a local folder, two
      daemons never running together.
- [x] 9. The same test through `rclone serve webdav` and `rclone serve s3`
      (skipped with a message when rclone is missing); a bench scenario
      "never online together" if it fits the harness.
      Outcome: `crates/cli/tests/cloud.rs` runs the same scenario on all
      three stores. No bench scenario: the harness times two live
      endpoints through its byte-counting proxy, and of the benched tools
      only Syncmax syncs with the two ends never online together, so
      there is nothing to compare (A: rclone bisync could, but needs a
      scheduled run on each side, outside the harness's model).
- [x] 10. Real providers made ready: env var names, a run script, and the
      exact list of what the user must provide in PENDING. Docs: D18, D20,
      ARCHITECTURE, SECURITY, HANDBOOK, CHANGELOG, this plan's outcome.

## Outcome (2026-12-16)

Met on the stand-ins and the local disk; the real-provider run waits on
the user's test logins.

| Check | Result |
|---|---|
| Never online together, simulator | V: 3,000 cloud-only seeds of 1,000 steps, 1,000 mixed of 600, 2,000 cloud-only of 300, every store fault and crashes on, 0 failed (CHANGELOG, steps 6 to 8) |
| GC safety (I6) | V: same seeds, GC on 2 or 3 devices, 22,770 packs deleted, no live chunk lost |
| GC has teeth | V: `gc_with_no_grace_loses_a_chunk`; the snapshot pack check also failed at once on a build that dropped a pack (step 7) |
| GC frees space | V: `gc_frees_garbage` |
| Real stand-ins | V: `crates/cli/tests/cloud.rs` on a disk folder, `rclone serve webdav`, `rclone serve s3` |
| Storage sees nothing | V: the same tests search every stored object for the file's name and content |
| Tests | V: `scripts/ci_local.sh` through the pre-push hook |
| Real providers | **Waits on the user**: logins for R2, a WebDAV account, Google Drive and OneDrive (PENDING); then `bash scripts/cloud_real.sh` |

Deviations: no bench scenario (step 9). One engine change: an empty
index batch carries progress when every version since a peer's mark came
from that peer (D20 point 8). Compaction keeps records of packs other
devices' GC deleted (PENDING follow-up).
