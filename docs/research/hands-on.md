# Hands-on: running the sync tools

We installed and ran the open-source tools that work from a script on Windows,
then pushed each one through the same six everyday scenarios. Raw numbers:
[lab/results/2026-12-14.md](../../lab/results/2026-12-14.md). Harness:
[lab/syncbench](../../lab/syncbench).

## What ran

| Tool | Version | Setup |
|---|---|---|
| Syncthing | v2.2.0 | Two instances, peer to peer, default folder settings |
| rclone bisync | v1.76.1 | Two devices, each syncing to one WebDAV "cloud" (rclone serve webdav) |
| Unison | 2.54.0 | Local root and a root served over a socket, default conflict handling |

Not run, and why: Dropbox, Google Drive, OneDrive, iCloud and Resilio need
accounts and desktop sign-in; FolderSync, Phone Link and Sefirah need a phone;
FreeFileSync is not on winget and is GUI-first. They are judged from sources in
[landscape.md](landscape.md).

## Method

- **Devices**: each device is its own folder and its own tool instance on one
  Windows 11 machine.
- **Wire bytes**: every byte between devices (or to the cloud stand-in) passes
  through a loopback proxy that counts both directions. Same meter for all tools.
- **Dataset**: 2,000 files of 1 to 32 KiB in 20 folders, plus one 64 MiB file.
  Random bytes, fixed seed, so every run uses identical data.
- **Scenarios**, in order on the same pair of devices:
  1. First sync of the whole dataset to an empty device.
  2. Overwrite 4 KiB in the middle of the 64 MiB file.
  3. Rename the folder holding the 64 MiB file.
  4. Delete 100 small files; then search everything the tool keeps on disk for
     the deleted contents ("can the user get them back?").
  5. Both devices edit the same file while apart.
  6. While apart: device a adds 100 files and edits 10; device b edits 5 others
     and deletes 5 others. Then they reconnect.
- **Checks**: converged (both devices hold identical files) and correct (they
  hold what a careful human expects; for scenario 5, no version was lost).
- **Limits**: loopback has no latency or loss, so times show CPU, disk and
  protocol overhead, not internet speed. One run per tool. Windows Defender was
  on, which slows every tool that writes many small files (assumed: not
  measured separately). Syncthing scans were triggered through its API rather
  than its default 10 s watcher delay, which favors Syncthing on time.

## Results

One run per tool on 2026-12-14. "Wire" is total bytes through the proxy.
For rclone every byte crosses the wire twice (up to the cloud, down to the
other device), which is inherent to syncing through a cloud.

| Scenario | Syncthing | rclone bisync | Unison |
|---|---|---|---|
| 1 First sync, 2,001 files, 96.1 MiB | 192 s, 101.7 MB | 267 s, 205.6 MB | 6.9 s, 103.0 MB |
| 2 4 KiB edit in 64 MiB file | 46 s, 174 KB | 14 s, **134.4 MB** | 1.2 s, 93 KB |
| 3 Rename the folder with the 64 MiB file | 31 s, 42 KB | 14 s, **134.4 MB** | 0.8 s, 12 KB |
| 4 Delete 100 files: recoverable afterwards | **0 of 100** | **0 of 100** | **0 of 100** |
| 5 Conflicting edits | Both kept; b's copy renamed `file00040.sync-conflict-<date>-<device>.dat` | Both kept, but **both renamed** (`.conflict1`, `.conflict2`); nothing left at the original path | **Skipped**: each device kept its own version, not converged, user must act |
| 6 Offline device returns | 92 s, correct | 17 s, correct | 1.1 s, correct |

All tools ended converged and correct in every scenario except Unison in
scenario 5 (V, [results](../../lab/results/2026-12-14.md)).

## What we learned

1. **Deletes are final by default, everywhere.** No tool kept a recoverable
   copy of any of the 100 deleted files. Syncthing and Unison offer versioning
   or backups, but users must find and switch them on. Syncmax keeps 30 days of
   history by default. (V)
2. **Cloud paths have no delta and no rename detection.** rclone moved 134 MB
   (the whole 64 MiB file up and down) for a 4 KiB edit and again for a folder
   rename. Syncthing moved 174 KB and 42 KB; Unison 93 KB and 12 KB. A cloud
   peer that stores chunks fixes both. (V)
3. **Per-file overhead dominates cloud sync of small files.** rclone took
   267 s for the first sync; Unison moved the same bytes directly in 6.9 s.
   Each small file is its own set of requests. Syncmax packs chunks into big
   files for the cloud. (V for this loopback WebDAV setup; real clouds add
   latency, so the gap is likely larger (A).)
4. **Conflict handling ranges from good to absent.** Syncthing keeps the file at
   its path plus a named conflict copy: the best of the three, but the copy is
   easy to miss. rclone keeps both versions yet leaves nothing at the original
   path, which breaks any app or link expecting that file. Unison leaves the
   conflict unresolved until a person runs it interactively. (V)
5. **Syncthing was slow here, cause not diagnosed.** It needed 192 s for a first
   sync that Unison did in 6.9 s, and 92 to 116 s to settle after a device came
   back. In the smoke run, logs showed file transfers starting only after extra
   connections were set up (Syncthing 2.x opens several per device), with 20 to
   30 s gaps between them; the full run was not inspected the same way.
   This may be specific to loopback or to this harness, so treat these times as
   unconfirmed (A). Its wire efficiency was good throughout (V).
6. **Unison is the efficiency bar** on a direct link: fastest everywhere and
   the fewest bytes for edits and renames. It is also limited to two hosts at
   a time, with no phone app and no unattended conflict handling. (V for
   speed and bytes; A for the rest, from its docs.)

## What this sets for Syncmax

Targets in [ARCHITECTURE.md](../ARCHITECTURE.md) ("Performance targets") use
these numbers: match Unison's speed and bytes on a direct link, beat rclone by
orders of magnitude on cloud paths, and score 100 of 100 on recoverable deletes.

## Not measured yet

Real network latency and loss, repeated runs, battery use on phones, and
scale beyond 2,000 files. These are listed in [PENDING.md](../PENDING.md).
