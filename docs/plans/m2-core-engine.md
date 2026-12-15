# M2 build plan: core sync engine, desktop to desktop

Milestone M2 of [syncmax-plan.md](syncmax-plan.md). Open items live in
[../PENDING.md](../PENDING.md); this file holds the plan and its deviations.

## Goal

Two Syncmax instances on this Windows PC keep one folder the same over iroh.
They pair, exchange indexes, move only the chunks the other side lacks,
resolve conflicts and keep history, all by the rules in
[../ARCHITECTURE.md](../ARCHITECTURE.md). A deterministic simulator checks the
never-lose-data rules over many seeds.

## Non-goals for M2

- Cloud peer and OpenDAL (`syncmax-store`): M3. M2 has no cloud peer, so the
  store crate starts in M3.
- Android, macOS, Linux, the Flutter app and FFI: M4 and later (D14).
- Chunk encryption at rest and folder-key wrapping with HPKE: they protect the
  cloud peer (M3). Between devices, iroh's QUIC already encrypts end to end.
- Relays and internet discovery. M2 dials static addresses with relays off,
  because n0's public relays need the user's OK (PENDING, spike a).
- Empty directories, symlinks, permissions and read-only bits: files only.
- Private keys in the OS key store: M2 keeps them in a file in the device's
  home folder. Recorded in [../SECURITY.md](../SECURITY.md).
- Text diff and three-way merge in a Conflicts view (needs the UI, M4).

## How success is measured

| Check | Target | Source |
|---|---|---|
| Bench scenario 1, first sync | Within 1.5x of Unison's 6.9 s, so under 10.4 s | ARCHITECTURE targets |
| Bench scenario 2, 4 KiB edit in 64 MiB | Under 200 KB on the wire | same |
| Bench scenario 3, folder rename | Under 50 KB, no re-transfer | same |
| Bench scenario 4, deletes | 100 of 100 recoverable | same |
| Bench scenario 5, conflict | Both versions kept on both devices, converged | same |
| Bench scenario 6, offline device returns | Converged within 5 s of reconnecting | same |
| Simulator | Many seeds, zero invariant violations; seed count and time recorded | ARCHITECTURE Testing |
| Memory | Chunking and transfer use fixed buffers; no buffer grows with file size | D14 |

The milestone row in the main plan says 1 million seeds. M2 records how many
ran and how long they took; if a million is out of reach on this PC, the gap
goes into PENDING with the measured rate.

## Design choices made here

These fill gaps in ARCHITECTURE or depart from it. Each one is in
[../DECISIONS.md](../DECISIONS.md) D15 once built.

1. **Sans-IO engine.** `syncmax-engine` takes messages and returns messages;
   it never touches sockets. File access goes through an `Fs` trait. The
   real daemon plugs in std::fs and iroh; the simulator plugs in an
   in-memory file system and message queues. The simulator runs the real
   engine and the real SQLite index (in memory).
2. **History keeps whole files.** A replaced or deleted file is renamed into
   `.syncmax/history/` on the same volume: atomic, no copy, and restorable
   with any file manager. ARCHITECTURE wants history in chunks, so that old
   versions of a big file cost only the changed chunks. That needs a chunk
   store, which M3 builds for the cloud peer anyway; moving history onto it
   is a follow-up in PENDING.
3. **Decide at apply time.** Remote entries wait in a `needs` table. The
   executor compares each one with the local entry when it runs, not when
   it arrived, so a local edit scanned in between turns into a conflict
   instead of being overwritten.
4. **A resolution is a new version.** Changed during step 5. The plan said
   a concurrent pair (L, R) resolves to `merge(L, R)` on every device. The
   simulator broke that (seed 1): two different pairs can merge to the same
   vector, say a tombstone and a resurrected file both at {d1:2, d2:2}, and
   the devices then hold different content under equal versions forever.
   Now a resolution that picks content (edit beats delete, a conflict)
   takes `merge(L, R)` bumped by the resolving device. Two devices that
   resolve the same pair make two versions; they meet once more, and the
   later (mtime, device) wins with no new conflict copy since the content
   is the same. Equal content still counts as no conflict and merges
   without a bump.
5. **Chunk lists as splices against a named base.** An entry carries
   (base path, base list hash, start, removed, added entries). Base is the
   previous version at that path, or, for a new path, any entry with the
   same content (this is how renames and copies cost nothing). If the
   receiver lacks the base, it asks for the full list in pages.
6. **Wire format**: Protocol Buffers through prost's derive macros, no
   `.proto` build step, length-prefixed frames on one QUIC stream per peer.
7. **Mass-change guard floor.** The guard trips at more than 1,000 changes,
   or more than 25% of the folder when that is at least 50 files, so that
   small folders do not trip it on every few edits.
8. **Bench byte counting**: iroh speaks QUIC over UDP, and the bench proxy
   counts TCP. The lab gets a UDP counting proxy with the same interface.
   The daemon also reports iroh's own byte counters. Changed in step 8: the
   adapter does not fail when the counts differ, because iroh's
   holepunching sometimes opens a direct path that skips the proxy. The
   report shows both counts (D16).

## Main risks

| Risk | Effect | Mitigation |
|---|---|---|
| fsync per file on Windows is slow | First sync misses 10.4 s | Measure; batch index commits; fsync in parallel threads if needed. Measured 2026-12-16: fsync was a small part; see D18 |
| The Python UDP proxy limits throughput or drops packets | Bench times reflect the proxy, not Syncmax | Large socket buffers; compare with an unproxied run and record both |
| iroh opens a direct path that skips the proxy | Wire bytes undercounted | Cross-check with iroh's counters (choice 8) |
| Engine bug loses data | Breaks the core promise | Simulator invariants before engine code; audit file system flags any destructive write |
| Scope: L-sized milestone | Spans sessions | Steps below verify one at a time; state goes into PENDING at each break |

## Simulator invariants

Checked by `sim` after every seed (and the audit ones at every step):

- **I1 converge**: after healing the network, all devices hold the same files
  and the same index, with nothing pending.
- **I2 never destroy** (audit, rules 1 and 2): the engine never writes into a
  user path in place, and never removes or overwrites a file unless the same
  content is kept elsewhere on that device (history or another path).
- **I3 no lost edit** (rules 3 and 4): every version a scan recorded either
  survives as a live file (at its path or as a conflict copy), or a later
  user action that saw it replaced it.
- **I4 only users delete**: a tombstone that wins over an edit must come from
  a user delete that saw that edit.
- **I5 verified content**: every live file holds bytes some user wrote; a
  corrupted chunk or a crash before fsync never shows up in a user path.

Faults the simulator injects: partitions and reconnects, message loss on a
dropped connection, corrupted chunks, crashes at any file-system call (with
unsynced data lost), clock skew, and user edits racing the engine.

## Steps

Each step ends with a check that runs in `scripts/ci_local.sh` or a recorded
result. Tick a box only when its check passed.

- [x] 1. Workspace (`crates/`, `sim/`), `syncmax-types` (ids, version
      vectors with property tests, file entries) and `syncmax-chunker`
      (streaming FastCDC 8/32/128 KiB with keyed BLAKE3, splice maths, reused
      from `spikes/chunker`). Check: tests, including flat memory on a large
      stream.
- [x] 2. `syncmax-fs`: `Fs` trait, std implementation with safe write
      (temp, fsync, verify, atomic rename), Windows name rules, folder marker,
      and `MemFs` with the audit and crash model. Check: unit tests.
- [x] 3. `syncmax-index`: SQLite schema for entries, chunk rows, needs,
      history, peers and devices. Check: unit tests.
- [x] 4. `sim`: device harness, network model, fault injection and the five
      invariants, plus scripted tests for rules 1 to 6, written against the
      engine API before the engine logic. Check: tests compile and fail for
      the right reason.
- [x] 5. `syncmax-engine`: scan, index exchange, splices, decide and resolve,
      executor, history, guard, marker, names. Check: scripted tests pass;
      simulator passes a fixed seed set in CI. Done 2026-12-14: 14 of 14
      rule tests pass, and `cargo test` (run by `scripts/ci_local.sh`; the
      repo has no GitHub CI for the workspace) runs seeds 0 to 39 plus the
      two regression seeds. Seeds 0 to 1999 pass in release (V, 91.6 s,
      22 seeds/s on 12 threads, 4,924 crashes and 16 corrupted chunks
      injected). The simulator found five bugs, all fixed with a test
      first: the version collision (choice 4), a fetch queue that lost
      track of chunk ids after a peer dropped or the folder went away
      (seeds 144, 228 and the crash test), and a simulator bug where a
      crash inside `disconnected` restarted a device later, mid-settle
      (seeds 1382, 1717). Seeds 2000 to 19999 then showed 5 of 18,000
      failing convergence through stalled needs (5b). Fixed with a test
      first: the set-aside was keyed by path, and a late "missing"
      answer for an old version marked the newer need at that path, which
      no later index batch cleared. Seeds 0 to 19999 then all pass in release (V, 2026-12-14, `--seeds 20000`: 978 s at 20 seeds/s on 12 threads, 50,097 crashes and 253 corrupted chunks injected).
- [x] 6. `syncmax-crypto` and `syncmax-net`: device keys, signed device
      records, SPAKE2 pairing, iroh transport and framing. Check: two
      endpoints pair and exchange frames in a test. Done 2026-12-14:
      `crates/net/tests/loopback.rs` passes (V, `cargo test -p
      syncmax-net`: pairing with the right code,
      a wrong code refused on both sides, frames up to 5 MiB both ways, an
      oversize frame refused). Changes from the plan:
      - The pairing code is text, `syncmax:<device id>@<address>/<secret>`,
        with an 80-bit secret in Crockford base32 (`XXXX-XXXX-XXXX-XXXX`).
        The 6-word code and the QR code come with the UI (M4).
      - Device keys and signatures use iroh's own key type (iroh-base), so
        the device id is the iroh endpoint id with no second Ed25519 crate.
      - SPAKE2 runs with both device ids as its identities, then each side
        sends a MAC to confirm the key. iroh's TLS already proves each key,
        so a man in the middle shows up as different ids and fails (V for
        the handshake in a unit test; A for the whole flow until the
        external review in SECURITY.md).
      - One QUIC connection per (peer, folder), not one stream per peer:
        the dialer's first frame names the folder, and the accepting side
        refuses folders it does not share with that peer.
      - iroh is built without default features: `tls-ring` (no hybrid
        ML-KEM key exchange), no port mapping, no metrics. With no relays
        iroh sends no probes anywhere (A: its net report only probes relay
        servers, read in the iroh 1.7.0 source). Choice 8's byte
        counts come from `Connection::stats()` instead.
      - The idle timeout is 10 s (iroh's default is 30 s), so a peer that
        vanished without closing is noticed sooner.
      - No membership log yet: a grant carries device records signed by
        the device that granted it. The signed log comes with the cloud
        peer (M3), which is what it protects against.
- [x] 7. `syncmax-cli` with the daemon: init, folder add, pair, status, scan,
      history list and restore, a file watcher, reconnect with backoff.
      Check: an end-to-end test syncs two homes on loopback. Done
      2026-12-14: `crates/cli/tests/e2e.rs` passes (V, `cargo test -p
      syncmax-cli`, 3 to 7 s, six runs in a row). Changes from the plan:
      - One crate holds both the command and the daemon; ARCHITECTURE's
        separate `syncmax-daemon` crate can split out when the app needs
        the daemon as a library.
      - Every command but `run` and `status` takes the home lock, so it
        runs while the daemon is stopped. A control channel is a follow-up
        in PENDING, and so is approving the mass-change guard.
      - Status goes to a JSON file per folder, which the bench polls.
      - Of two paired devices, only the one with the smaller id dials, so
        a pair never holds two links for one folder.
      - `run --stop-on-stdin-close` lets the bench stop a daemon cleanly
        on Windows, where a parent cannot simply send Ctrl-C to one child
        (A: only a Ctrl-Break to a new process group works there).
- [x] 8. Bench: UDP counting proxy, Syncmax adapter, run all six scenarios,
      results in `lab/results/`, compared with the targets. Check: the run.
      Done 2026-12-14: `lab/results/2026-12-14-syncmax.md`, all six
      converged and correct (V, full dataset, one run). Against the targets:

      | Scenario | Target | Result | Status |
      |---|---|---|---|
      | 1 first sync | under 10.4 s | 14.18 s | missed; met 2026-12-16 (D18) |
      | 2 4 KiB edit | under 200 KB | 42,111 B | met |
      | 3 rename | under 50 KB | 426 B | met |
      | 4 deletes | 100 of 100 recoverable | 100/100 | met |
      | 5 conflict | both kept, converged | both on both devices | met |
      | 6 offline returns | converged within 5 s | 3.58 s, daemon start included | met |

      Scenario 1: a first scan of the same dataset takes 0.58 s (V, `syncmax
      scan`, 2026-12-14), so about 13.6 s go to fetching and applying on b.
      Which part of that is slow is not measured (U); PENDING has the item.
      Fixed 2026-12-16 (D18): 5.91 s median of three runs (V,
      `lab/results/2026-12-16-syncmax*.md`). The suspect below, per-file
      fsync, was 0.9 s of b's 9.3 s busy; the stages are in
      `lab/results/2026-12-16-first-sync-profile.md`.
      Changes from the plan:
      - The daemon syncs on its own when a file changes, so the harness
        opens the timed window before the change for "live" tools; before
        this fix the 4 KiB edit showed 138 bytes (D16).
      - Scenario 1 builds the dataset beside `a` and moves it in, so the
        harness's hashing stays outside the window for every tool.
      - In scenarios 5 and 6 iroh counted far more than the proxy (35,481
        and 506,747 against 1,200 and 2,400 bytes): after b restarts, iroh
        sometimes reaches it directly. Scenarios 1 to 4 match to the byte.
      - `--label` names the result files, so a one-tool run keeps the
        day's run of the other tools.
- [x] 9. Long simulator run with the seed count and rate recorded; docs:
      DECISIONS D15, ARCHITECTURE status, SECURITY, HANDBOOK, CHANGELOG.
      Done 2026-12-14: seeds 0 to 19999 in release, 0 failed, 978 s at 20
      seeds/s on 12 threads (V, item 5b). The million seeds in the M2
      milestone row would take about 14 hours at that rate; PENDING has
      the item.
