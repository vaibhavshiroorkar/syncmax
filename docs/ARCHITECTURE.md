# Syncmax architecture

How Syncmax works inside. The product plan is in
[plans/syncmax-plan.md](plans/syncmax-plan.md); the reasons behind each choice
are in [DECISIONS.md](DECISIONS.md); the threat model is in
[SECURITY.md](SECURITY.md).

Status: the core engine is built for desktop to desktop (M2, Windows): the
engine, the index, pairing, the iroh transport and the `syncmax` command and
daemon. Where M2 departs from this design (whole-file history, a text pairing
code, no membership log yet, keys in files) is listed in
[plans/m2-core-engine.md](plans/m2-core-engine.md) and
[DECISIONS.md](DECISIONS.md) D15. The cloud peer, the app and the phone
platforms are design only. Claims about libraries carry the labels from
[research/landscape.md](research/landscape.md) (V verified, A assumed, U unknown).

## One picture

```
 +-------------------- every device --------------------+
 |  UI shell (Flutter)      OS integration (native)     |
 |  tray, phone app         Files on demand, share      |
 |        |                 sheet, background jobs      |
 |        +----------+----------+                       |
 |                   |  FFI (flutter_rust_bridge,       |
 |                   |       UniFFI for extensions)     |
 |  +----------------v-----------------------------+    |
 |  |               syncmax core (Rust)            |    |
 |  |  fs: watch, scan, safe write                 |    |
 |  |  chunker -> crypto -> index (SQLite)         |    |
 |  |  engine: versions, conflicts, history        |    |
 |  |  net (iroh)          store (OpenDAL)         |    |
 |  +-------+------------------------+-------------+    |
 +----------|------------------------|------------------+
            | QUIC, end-to-end       | encrypted packs and
            | encrypted              | signed logs only
            v                        v
   other devices, direct      any storage the user already has:
   or via a relay that        Google Drive, OneDrive, Dropbox,
   sees only ciphertext       S3/R2/B2, WebDAV, SFTP, USB disk
```

Two ideas carry the design:

1. **Devices sync directly** whenever they can reach each other: LAN first,
   then hole-punched internet, then a relay.
2. **A "cloud peer" fills the gaps.** Any storage the user already has becomes
   an always-on, blind member of the sync group. Devices drop encrypted changes
   there; others pick them up later. Nobody needs to be online at the same time,
   and the storage provider never sees a file name or a byte of content.

## Modules

Each module is a Rust crate with one job. Shells never touch the file system
or network directly; they call the core.

| Crate | Job |
|---|---|
| `syncmax-types` | Shared types: ids, file entries, version vectors, events |
| `syncmax-crypto` | Keys, wrapping, chunk and metadata encryption, signatures |
| `syncmax-chunker` | Content-defined chunking (FastCDC) and BLAKE3 keyed hashing |
| `syncmax-index` | SQLite store of file entries, chunks, history, peers |
| `syncmax-fs` | Watchers, scanner, safe writes, per-OS file name rules |
| `syncmax-engine` | Sync state machine, conflict rules, history and retention |
| `syncmax-net` | iroh transport, wire protocol, pairing |
| `syncmax-store` | Cloud peer: pack and log format on top of OpenDAL |
| `syncmax-send` | One-off transfers and share links |
| `syncmax-ffi` | Bindings: flutter_rust_bridge for the app, UniFFI for Swift/Kotlin extensions |
| `syncmax-daemon`, `syncmax-cli` | Desktop background service and command line |

Outside the core:

| Folder | Job |
|---|---|
| `apps/syncmax` | Flutter UI for all five platforms |
| `platform/android` | Kotlin: WorkManager jobs, DocumentsProvider, share target, notification listener |
| `platform/apple` | Swift: File Provider extensions (iOS, macOS), background tasks, share extension |
| `platform/windows` | Rust: Cloud Files API sync root, Explorer context menu |
| `sim` | Deterministic simulator for the engine (see Testing) |
| `lab` | Benchmark harness that runs Syncmax and competitors through the same scenarios |

Swapping a piece means swapping one crate. `syncmax-net` and `syncmax-store`
sit behind traits, so a different transport or storage library can replace
iroh or OpenDAL without touching the engine.

## Identity, pairing and the "space"

- Each device has an Ed25519 key pair. Its public key is its address on the
  network (iroh dials by key, not IP (V, iroh 1.0 docs)). The private key lives
  in the OS key store: DPAPI or Credential Manager on Windows, Keychain on Apple,
  Android Keystore, Secret Service on Linux.
- A user's devices form a **space**. A space has a random root key. No account,
  no email, no server.
- **Pairing**: the new device shows a QR code (or a 6-word code) holding its
  public key and a one-time secret. An existing device scans it and both run a
  PAKE (SPAKE2) over the connection, so a man in the middle cannot join. The
  existing device then adds a signed "device added" record to the space's
  membership log and hands over the keys of the folders it shares.
- **Membership log**: append-only, every entry signed by an existing member.
  Every device verifies the whole chain, so the cloud peer cannot add a device.
- **Recovery phrase**: the space root key as 24 words. With the phrase and the
  cloud peer, a brand-new device can restore everything even if every old device
  is lost. Without a cloud peer the phrase restores membership only.
- **Removing a device**: a signed "device removed" record, then new folder keys
  for future writes. A removed device keeps whatever it already had; no system
  can take back copies, and the UI says so.

## Data model

A **folder** is the unit of sharing. Each folder has its own random 256-bit key,
wrapped to each member device with HPKE (RFC 9180).

A **file entry**:

```
path            relative, normalized to NFC, "/" separators
kind            file | dir | symlink
size, mtime     mtime is a hint only, never used to order changes
mode            portable subset: executable bit, read-only
chunks          list of (chunk_id, length)
version         version vector: device_id -> counter
deleted         tombstone flag, kept until every member has seen it
origin          device that made this version
sequence        local, monotonic; lets peers ask "what changed since N"
```

**Chunks**: FastCDC with min 8 KiB, average 32 KiB, max 128 KiB (real mean
about 40 KiB). Content-defined boundaries mean an insert changes only nearby
chunks; fixed-size blocks (Syncthing's 128 KiB) shift everything after an
insert, which costs half the file for an insert at the middle (V, D11).
`chunk_id = BLAKE3-keyed(folder_chunk_key, plaintext)`. The key makes ids
useless to anyone outside the folder, so the cloud cannot test "does this user
have file X". Dedupe works within a folder.

A 4 KiB edit in a 64 MiB file costs about 50 KB at the median and 196 KB at
worst. When a file changes, its chunk list travels as a splice (start, removed
count, new entries), never in full: the full list of a 10 GiB file is about
10.7 MB. Measured in spike M1 (b); see [DECISIONS.md](DECISIONS.md) D11.

## How a change travels

```
edit on device A
  -> watcher event (or periodic rescan as backup)
  -> scanner: size+mtime+inode changed? then chunk and hash
  -> index: new entry, bump A's counter in the version vector, new sequence
  -> announce to connected peers ("changes since N")
  -> append to A's change log on the cloud peer, upload missing chunks in packs

device B receives the entry
  -> compare version vectors:
       new dominates old  -> apply
       old dominates new  -> ignore (stale)
       concurrent         -> conflict (rules below)
  -> find needed chunks: local index first (renames and copies cost nothing),
     then fastest connected peers in parallel, then cloud packs
  -> write temp file in the same folder, fsync, verify hash
  -> stash the replaced version in history, then atomic rename over the target
     (new files finish in batches: placed several at once, one index commit, D19)
```

## Never lose a file

These rules are the product's core promise. Each one has a simulator test.

1. **No in-place writes.** Temp file, fsync, verify, atomic rename.
2. **Everything replaced or deleted goes to history first.** Default retention
   30 days, capped by a disk budget the user can see (D31: per device,
   pruned hourly; a version under a day old outlives the budget). History stores chunks, so
   keeping old versions of a big file costs only the changed chunks.
   One exception: Remove from this device (below).
3. **Edit beats delete.** If one device deletes a file another device edited,
   the edit survives and the user gets a notice.
4. **Concurrent edits keep both.** The version with the later mtime stays at the
   path (ties broken by device id). The other becomes
   `name (conflict, Pixel 9, 2026-12-14 1032).ext` and appears in the Conflicts
   view with "keep mine / keep theirs / keep both" and a diff for text files.
   History holds the common ancestor, so a three-way merge for text is possible.
   The app's view and its three choices exist since D23; the text diff
   does not yet. The side not kept goes to history.
5. **Mass-change guard.** If one batch would delete or overwrite more than 25%
   of a folder (or more than 1,000 files), sync pauses for that folder and asks.
   The user sees the files and lets them through in the app. That yes covers
   the number shown and is used up as those changes are applied; what comes on
   top is measured by the same limits. It ends with a restart (V, D38, the
   `rule_5` tests in `sim/tests/rules.rs`).
6. **Missing folder is not "everything deleted".** A marker file in the folder
   root; if the root or marker vanishes (unplugged drive), the folder stops.
   The marker is read just before anything changes, at each scan, and every
   5 s for the status (V, D48).
7. **Names that cannot exist on a target OS** (`CON`, trailing dots, `:` on
   Windows, case-only differences on case-insensitive disks) are held back with
   a clear message and a rename button, never silently mangled.

### One-way folders (D27)

V, checked by the direction tests in `sim/tests/rules.rs`. Rules 3 and 4
compare shared versions. A receive-only edit stays local until the user
changes direction. A newer shared version takes the path and the local
edit goes to history under rule 2. With Keep files deleted elsewhere,
the device holds a deletion until the user changes that setting or
explicitly undoes a local edit. Send only holds incoming versions.
Neither choice changes the protocol or the cloud peer.

### Files removed from one device (D47)

V, checked by `sim/tests/remove.rs` and by random seeds with
`--remove-ops`. The user can remove a file from one device only, to free
its space. Its index row stays, marked as not here, so the missing file
is not a delete.

This is the one place where bytes go without a history copy. In its place:

- The device first asks every connected device: do you hold these bytes,
  and do you know this version of the file? It removes nothing without a
  yes.
- A device says no while it is removing that file itself, if its copy is
  gone, changed or ignored, or if the folder is stopped. So devices that
  remove a file at the same moment cannot drop its last copy.
- The mark is on disk before the file goes. A crash in between leaves the
  file, and the next scan clears the mark.

A marked file is announced to nobody, so no device asks this one for its
bytes. A newer version is noted without its bytes. Two versions made
apart are left to the devices that have them. A delete elsewhere ends the
mark. The cloud peer is never asked, so a device that syncs with a cloud
only cannot remove files this way.

### Rename and move from the app (D52)

V, checked by `sim/tests/moves.rs` and by random seeds with `--move-ops`.
To the other devices a move is a new file and a delete. The engine refuses
a move, before anything changes, if the new file would not reach them: its
bytes are not here, its new name is ignored or impossible, or a change to
it is waiting. A taken name gets a number (D58). The disk moves first, then the index records all
new files and after them the deletes. A crash in between is repaired by
the next scan. Nothing is replaced, so this device keeps no history copy;
the others keep one, as for any delete.

### Empty folders (D57)

V, checked by `sim/tests/folders.rs` and by random seeds with `--dir-ops`.
An empty folder is an index entry of zero bytes at
`<folder>/.syncmax-folder`. The engine makes or removes the folder and
never writes that file. Older versions do write it, and so get the folder.
The engine removes only folders that are empty, so a file nobody synced
yet keeps its folder. Where a file and an empty folder have one name, the
folder gives way.

### Ignored paths (D28)

V, checked by `sim/tests/ignores.rs` and the simulator's audit of every
engine call. An ignored path is outside these rules' reach on this
device: the engine never moves, replaces or deletes it, and it never
deletes it on another device. Its last shared version stays in the
index. When it stops being ignored, the local file meets waiting
versions under rules 3 and 4. A directory deleted elsewhere stays here
while it holds ignored files. A conflict copy is ignored only when its
original is, so rule 4 always keeps both sides.

## Cloud peer format

The storage needs only list, get, put and delete. No locks, no atomic rename,
no server code. That is what lets it run on Google Drive or a USB stick.

```
syncmax/v1/
  folders/<folder-id>/
    logs/<device-id>/<n>.seg     change log segment n (16 hex digits), sealed and signed
    logs/<device-id>/<n>.snap    snapshot of that device's state at segment n
    packs/<xx>/<random-id>.pack  many sealed chunks plus a sealed index
    gc/<device-id>.cond          packs this device's GC condemned, and since when
    leases/<device-id>.lease     advisory GC lease, one per device
  members/<device-id>/<n>.log    signed membership entries (not built; M3 trusts
                                 the device ids in the folder's config)
```

Built in M3 as `crates/store` (D20). Each segment names the hash of the
one before, so a store that drops, swaps or replays segments breaks the
chain and readers stop there. Every 64 segments a device writes a
snapshot and later deletes what it covers (D18 C1). In the daemon, one
thread per folder and store runs a `CloudPeer`, which the engine sees as
one more peer.

- **Each device writes only its own files.** Two devices never write the same
  object, so there are no write races on dumb storage.
- **Packs** bundle chunks into files of about 8 MiB (restic's idea (A)). The
  bench showed per-file overhead dominates cloud sync of many small files
  (see [research/hands-on.md](research/hands-on.md)); packs cut requests by
  roughly the pack size divided by the average file size.
- **Garbage collection**: mark, condemn, and delete after a 7-day grace
  period, so a device that was offline for a week never finds its chunks
  gone. The rules are safe for any number of devices running GC at once,
  so no object is shared and no conditional write is needed (some servers
  ignore them, V, D12); a per-device lease only saves work (D18). A
  deleted pack stays on its runner's record while a stale list could still
  show it (D18 G6). The simulator checks after every step that each chunk
  a committed log names sits in a pack that exists (I6).
- **Providers**: through OpenDAL (V): S3-compatible (R2, B2, MinIO), WebDAV
  (Nextcloud, most NAS boxes), Google Drive, OneDrive, Dropbox, SFTP, plus a
  local or USB folder. Per-provider rate limits and quirks get their own tests
  in M3.

## Network

- **iroh 1.0** (V): QUIC connections addressed by public key, hole punching, relay
  fallback; secondary sources report about 90% direct connections (A).
- **LAN first**: local discovery so two devices on the same Wi-Fi never touch
  the internet.
- **Relays**: Syncmax runs its own `iroh-relay` (open source (V)) on a free VM.
  Relays forward QUIC packets they cannot decrypt.
- **Wire format**: Protocol Buffers (prost), with a version and capability
  handshake so old and new versions interoperate.
- **Transfer**: many chunks in flight over QUIC streams, multi-source pulls when
  several peers have the data, resumable at chunk granularity.
- **Rules the user sets**: per folder and device, not on mobile data, not on
  metered networks, only while charging (V, D29: an unmet rule holds the
  folder's pause gate, so it waits as a paused folder does and resumes on its
  own). Defaults: a phone waits for Wi-Fi for the whole folder; a PC has no
  rule on. Planned: bandwidth caps and LAN-only (app settings G6, 0.4), and
  small changes allowed on mobile data.

## Platforms

| Platform | Background sync | Files on demand | Notes |
|---|---|---|---|
| Windows | Daemon as a per-user background process | Cloud Files API placeholders, like OneDrive (A) | First desktop target (the developer's machine) |
| macOS | Login item daemon | File Provider extension (A) | Needs an Apple developer account to ship |
| Linux | systemd user service | Full copies first; FUSE later | Flatpak and AppImage |
| Android | WorkManager jobs, expedited on change; `dataSync` foreground service only for user-started big transfers, because Android 15 caps it at 6 h per 24 h (V) | DocumentsProvider, so Syncmax folders appear in the system file picker (A) | Use Storage Access Framework, not "all files access", to stay inside Play policy (A). M4 built the jobs (no foreground service at all) and `SafFs`; SAF cannot set file times, so `Fs::keeps_mtime()` is false there (V, emulator, D17) |
| iOS | No continuous background. BGProcessingTask while charging, background URLSession for uploads (A) | File Provider (replicated) extension; forum reports a ~20 MB memory cap in the extension (A, [forum](https://developer.apple.com/forums/thread/804378)) | The cloud peer matters most here: the phone uploads when iOS lets it, others pick up later |

## Quick send

- **To your own device**: share sheet or right-click, "Send to Laptop". Goes
  straight over iroh, LAN speed when nearby, resumable, lands in an Inbox folder.
- **To anyone**: Syncmax makes a link. The file is encrypted, uploaded to the
  user's cloud peer (or a small temporary store), and the key sits in the URL
  fragment (`#...`), which browsers never send to the server. The recipient's
  browser decrypts it. No app needed.
- **Nearby non-Syncmax devices**: hand off to the OS share sheet (Quick Share,
  AirDrop). Syncmax does not try to speak those protocols.

## Device link (later milestone)

Built on the same paired connection: clipboard sync (opt-in), Android
notifications on the desktop, browse the phone's storage from the PC (Sefirah's
best idea), ring my phone, media controls. iOS allows much less here (no
notification mirroring, limited background clipboard (A)); the UI shows only
what each pair of devices can actually do.

## Performance targets

Measured with the `lab` bench on the fixed dataset (2,000 small files, one
64 MiB file). Competitor numbers come from
[research/hands-on.md](research/hands-on.md).

| Scenario | Target |
|---|---|
| First sync, LAN | Within 1.5x of the fastest tool measured (Unison, 6.9 s) |
| 4 KiB edit in 64 MiB file | Under 200 KB on the wire, peer or cloud path (rclone: 134 MB) |
| Folder rename | Under 50 KB on the wire, no re-transfer |
| Deletes | 100% recoverable for 30 days by default |
| Conflicting edits | Both versions kept on every device, converged, shown in UI |
| Offline device returns | Converged within 5 s of reconnecting on LAN |
| Idle | Near zero CPU; no polling loops |
| Scale | 1 million files per folder; desktop core under 200 MB RAM at that size; iOS extension under 15 MB |

## Testing

- **Deterministic simulator** (`sim`): many devices, a cloud peer and a network
  run in one thread with a seeded clock and random partitions, crashes, clock
  skew and slow disks. After every run it checks the invariants: all devices
  converge, no version that ever existed is unrecoverable within retention, no
  device applies a change it cannot verify. The goal is millions of seeds;
  M2 ran 20,000 in release (978 s on 12 threads, 2026-12-14). Same approach
  as FoundationDB and TigerBeetle (A).
- **Property tests** (proptest) for the chunker, version vectors and conflict
  rules.
- **Fuzzing** (cargo-fuzz) for every decoder of untrusted input: wire messages,
  packs, logs.
- **Crash tests**: kill the process mid-write in a loop, then check the folder
  and index agree.
- **Lab bench**: the harness in `lab/` runs Syncmax (adapter since M2) next
  to Syncthing, rclone and Unison on every release.
- **Platform matrix in CI**: Windows, macOS, Linux builds and tests; Android
  emulator; iOS simulator.

## Versioning and upgrades

The wire protocol, the index schema and the cloud format each carry a version.
Devices negotiate the highest common protocol. Index migrations run at start.
A new cloud format version is written only after every member device supports
it.

App updates: stores handle Android and iOS. On desktop the app checks a signed
release feed (GitHub Releases) and installs signed builds only; a device that
falls behind the space's protocol version keeps syncing read-only and says
"update to keep editing" rather than stopping.
