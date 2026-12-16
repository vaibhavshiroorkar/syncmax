# First sync: where the receiving device spent its time, 2026-12-16

Bench scenario 1 (2,000 small files of 1 to 32 KiB in 20 folders, one
64 MiB file, 96.1 MiB) missed its target: 14.18 s on 2026-12-14 against
10.4 s. This file records the measurement behind the fix (D19).

Machine: Windows 11, AMD Family 25 Model 33. A qemu emulator and three
Gradle daemons of other work ran in the background all session (load about
27%), so single runs vary by up to 2.6 s (V: the same build gave 7.8 s and
10.4 s minutes apart).

## Method

Temporary stage timers in the engine and the daemon, on only when
`SYNCMAX_PROFILE` was set. Each daemon printed running totals every second
to its log in `lab/.work/syncmax/`. The timers were removed before the
commits; nothing of them is in the code. Every run was the full bench for
Syncmax only (`--tools syncmax --label prof`), so the other tools' results
were not touched. The scenario 1 seconds below come from the bench log of
each run; only the fix-1 run and the final runs kept their results files.

## Scenario 1 by step (one run each unless noted)

| Code | Scenario 1 | Results file |
|---|---|---|
| v0.2.0 (`7d76e47`), timers on | 11.3 s, 13.1 s | run logs only |
| Fix 1: case-twin index, no re-deciding while job slots are full | 9.1 s | `2026-12-16-syncmax-fix1.md` |
| Fix 2: new files placed in batches, 4 threads, one commit per batch | 7.8 s, 10.4 s, 8.7 s | run logs only |
| Fix 3: small files' chunks requested first | 8.5 s | run log only |
| Fix 4: 256 files assembled at once (was 64) | 6.6 s | run log only |
| Final, timers removed | see below | see below |

## Stages on the receiving device b (totals for the 2,001 files)

"Busy" is the daemon's folder thread working rather than waiting for a
frame. Blank cells were not timed in that run.

| Stage | v0.2.0 (13.1 s run) | Fix 1 (9.1 s) | Fixes 1 to 4 (6.6 s) |
|---|---|---|---|
| Busy, whole sync | 9.34 s | 5.71 s | 4.07 s |
| Windows case-twin check | 2.06 s, 61,818 calls | 0.014 s, 2,002 calls | 0.016 s, 2,002 calls |
| Index read per queued need (`get_file`) | 0.40 s, 61,818 calls | 0.012 s | 0.014 s |
| Create temp file | 1.18 s | 0.89 s | 1.02 s |
| fsync | 0.92 s | 0.81 s | in placement |
| Verify (read back, hash) | 0.50 s | 0.41 s | in placement |
| Move into place (link and unlink) | 1.88 s | 1.60 s | in placement |
| Set mtime | 0.39 s | 0.33 s | in placement |
| Placement (fsync to mtime), batched | | | 2.39 s in 26 calls |
| Index commits | 0.59 s, 2,001 | 0.55 s, 2,001 | 0.08 s, 25 |
| Waiting, from a's scan to the end (A: includes the index's trip) | about 1.9 s | | about 0.2 s |

What the numbers say:

- Per-file fsync, the suspect in the M2 plan's risk table, was 0.92 s of
  9.34 s (V). It was not the main cost.
- The biggest single cost was the case-twin check (rule 7): `apply()`
  decided every queued need again on every poll, about 31 times each, and
  the `COLLATE NOCASE` query scanned the whole `files` table each time (V:
  `EXPLAIN QUERY PLAN` gave `SCAN files`).
- One file at a time, each new file cost about 2.7 ms of system calls on
  this machine. A standalone test of the same calls on 2,000 files of
  16 KiB took 4.3 to 6.3 s on one thread and 1.5 to 1.7 s on four, and
  eight threads were no faster than four (V, 2026-12-16). Folder sharing
  did not matter: all files in one folder took 1.7 to 2.3 s on four.
- In the daemon, four threads overlap about 2.5 times (sum of item times
  over wall time, from a probe in `place_temps`), and each item takes
  longer under load: 2.9 ms against 1.7 ms alone. The net is about 1.2 ms
  a file.
- After batching, b still waited about 1.2 s early on. Small files' chunk
  requests sat behind the 64 MiB file's: a request queued behind up to
  16 MiB of big-file answers, once per 64 files. Requesting small files
  first alone gave 8.5 s; with 256 files at once, 6.6 s.

What is left on b (fixes 1 to 4): creating temp files, 1.02 s, still one
at a time; placement, 2.39 s; the rest under 0.7 s.

## Final runs

The code at `f0a318d` (fixes 1 to 4, no timers), three full bench runs in a
row, then v0.2.0 (`7d76e47`) once in the same sitting as the "before". All
runs: all six scenarios converged and correct.

| Build | Scenario 1 | Results file |
|---|---|---|
| v0.2.0 | 10.08 s | `2026-12-16-syncmax-before.md` |
| `f0a318d`, run 1 | 7.26 s | `2026-12-16-syncmax.md` |
| `f0a318d`, run 2 | 5.68 s | `2026-12-16-syncmax-run2.md` |
| `f0a318d`, run 3 | 5.91 s | `2026-12-16-syncmax-run3.md` |

Median 5.91 s against the 10.4 s target: met (V, three runs). That is also
under Unison's 6.9 s from 2026-12-14 (`2026-12-14.md`), though Unison was
not rerun today.

The other targets in the same three runs: scenario 2, 41,762 to 42,405
bytes (under 200 KB); scenario 3, 504 to 569 bytes (under 50 KB);
scenario 4, 100 of 100 recoverable; scenario 5, both versions on both
devices; scenario 6, 1.87, 3.37 and 4.64 s (under 5 s, but see PENDING:
one profiled run took 5.0 s).

In two of the four runs the proxy counted 0 bytes for every scenario
while iroh counted the full amount: iroh reached b directly from the
start, not only after a reconnect (D16). Byte figures above are iroh's
where the proxy saw nothing.
