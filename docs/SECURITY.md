# Security

This file is the threat model Syncmax must meet. Each risk is labeled
**verified**, **assumed** or **unknown** by how sure we are the countermeasure
works. Status says where the work stands: "design" means not built yet,
"M2" means built in the M2 core engine (the `syncmax` command and daemon).
A countermeasure stays **assumed** until a test or review proves it.

## What is worth protecting

1. **File contents and names.** The most sensitive asset.
2. **The set of files**: sizes, counts, folder shapes, change times.
3. **Device keys and folder keys.** Whoever holds them holds the files.
4. **Availability of the user's own data**: a bug that deletes files is a
   security failure too.
5. **Who syncs with whom**: device ids and IP addresses.

## Who we defend against

| Attacker | Can do | Must not be able to |
|---|---|---|
| Cloud storage provider (Drive, Dropbox, S3) | Read, delete, roll back or reorder any object Syncmax stores | Read contents or names; add a device; slip in a fake or old change unnoticed |
| Relay operator (including us) | See which device keys connect and when, and traffic volume | Read or alter traffic |
| Network attacker on Wi-Fi | Watch and tamper with packets | Read, alter or join |
| Someone with a stolen, locked device | Take the disk | Read keys without the OS unlocking them |
| A removed device | Keep what it already synced | Read anything written after removal |
| Malicious file from a paired device | Send crafted names and contents | Escape the sync folder (path traversal), crash the parser |
| Supply chain | Ship a bad dependency | Reach users unnoticed |

## Risks and countermeasures

| # | Risk | Countermeasure | Confidence | Status |
|---|---|---|---|---|
| 1 | Cloud reads files | Chunks, log segments and pack indexes sealed with XChaCha20-Poly1305 under a key derived from the folder key; object names hold only random ids, device ids and numbers | verified: the cloud end-to-end tests search every stored object for a file's name and content (`crates/cli/tests/cloud.rs`, disk, WebDAV and S3 stand-ins) | M3 |
| 2 | Cloud learns which known files a user has | Chunk ids are BLAKE3 keyed with a per-folder key, so they cannot be matched against public files | assumed | design |
| 3 | Cloud sees file sizes and counts | Chunks packed into ~8 MiB packs; pack sizes still leak totals. Accepted: we hide names and contents, not volume | assumed | accepted risk |
| 4 | Cloud forges, replays or rolls back changes | Every log segment sealed, then signed by its device with its path bound in; each names the hash of the one before; a reader keeps its last segment and hash in its cache and stops at any break, and GC deletes nothing while a chain is broken (D18 G1). A store can still withhold new segments: devices then see old state, never wrong state | verified for tampered, truncated, moved and re-signed segments (`crates/store/src/segment.rs` tests) and for chains in the simulator (I7); withholding is accepted | M3 |
| 4b | Cloud learns who syncs and how much | Object paths show the folder id, each writer's device id (a public key) and segment numbers; sizes and times show activity. Accepted: names and contents are hidden, metadata is not | assumed | accepted risk |
| 5 | Cloud or relay adds a device | Pairing: SPAKE2 over an iroh link to the device id in the code, then a BLAKE3 MAC key confirmation; the 80-bit code allows one attempt. The grant's device records are signed by the device that adds them. Membership log signed by an existing member: not built | verified that a wrong code fails on both sides (`crates/net/tests/loopback.rs`); assumed beyond that | pairing M2; membership log design |
| 6 | Network attacker | QUIC with TLS 1.3, peers authenticated by their key (iroh 1.7). A dial names the peer's id; the daemon refuses a device not paired for the folder it asks for | assumed: no test covers the refusal yet | M2 |
| 7 | Key theft from disk | Keys in the OS key store (DPAPI, Keychain, Android Keystore, Secret Service). **Gap in M2**: the device key (`device.key`) and the folder keys (`config.json`) are plain files in the home folder, protected only by the user profile's file permissions | assumed | M2 gap; OS key store design |
| 8 | Removed device reads new data | Direct sync: every device that heard of the removal refuses it (D62); one that has not heard, or is older than 0.2.31, still syncs with it. Cloud stores: key rotation is not built, so Remove refuses for a folder that uses one. What it already has stays readable, and the app says so | V for direct sync in `crates/app/tests/members.rs` | 0.2.31; rotation design |
| 9 | Path traversal or bad names from a peer | Every remote path is checked (no `..`, no absolute path, no empty segment) when it arrives and again before any write; names Windows cannot hold are held back | verified by unit tests in `crates/fs/src/names.rs`; not fuzzed | M2 |
| 10 | Parser crashes or memory bugs | Rust; frames capped at 16 MiB (verified by `crates/net/tests/loopback.rs`); every decoder of untrusted input fuzzed in CI (not built) | assumed | cap M2; fuzzing design |
| 11 | Sync bug deletes data | History of every replaced or deleted version for 30 days; mass-change guard; simulator checks "no version lost" | verified for the simulated world: 20,000 seeds with crashes and corrupt chunks pass every invariant (release run, 2026-12-14). Assumed on real disks | M2 |
| 12 | Bad dependency | `cargo-deny` and `cargo-audit` in CI; pinned lockfile; minimal dependency list reviewed per release | assumed | design |
| 13 | Lost recovery phrase | Without it and without any device, data is gone. By design: no backdoor. The setup flow makes the user confirm they saved it | assumed | design |
| 14 | Relay sees metadata (who talks to whom) | Accepted for relayed connections; LAN and direct connections skip the relay. M2 runs with relays off and no address lookup, so nothing outside the two devices sees a connection; devices must reach each other directly | unknown how much hole punching avoids it in practice | M2 relays off; accepted risk once on |
| 15 | Someone reads the pairing code | The code works once: one attempt, right or wrong, then `pair listen` exits | assumed | M2 |
| 16 | Someone photographs the QR on the PC screen | Same code as row 15, so the same one attempt; the page shows it only after the user asks, and closing the page cancels it | assumed | M4 |
| 17 | Another Android app reads Syncmax's keys | The phone's home (device key, folder keys) is in the app's private `filesDir`, which other apps cannot read without root. Same gap as row 7: not in the Android Keystore yet | assumed | M4 gap |
| 18 | The phone app reaches more files than the user chose | Folders come only from the system picker (SAF), one tree per folder; no storage permission is requested; only the phone's own storage provider is accepted | assumed | M4 |
| 19 | A fake update (a hijacked release, account or download) | Each release is signed with a key only the maintainer holds; the app pins the public key and installs only an update whose signature checks. HTTPS from GitHub alone is not trusted. Android also refuses an APK signed with another key | assumed | design (app settings G16) |
| 20 | Local edits on a receive-only device reach peers or cloud storage | Skip private entries in index batches. Ask before switching to a mode that sends edits. Direction does not revoke access to previously shared files. | V for direct and cloud sync in `sim/tests/rules.rs` and `sim/tests/cloud.rs`. U for hostile paired peers. | D27 |
| 21 | A pattern change deletes files, or an ignored file leaks to peers or cloud storage | Ignored paths are not scanned, sent or applied; their rows stay; Make the others match skips them. | V in `sim/tests/ignores.rs` and `sim/tests/cloud.rs`, with the simulator's audit of engine calls on ignored paths. | D28 |
| 22 | A bug report, which is public, gives away names, paths, keys or addresses | The diagnostic report is built from counts, switches and fixed words. A log line keeps its fixed text apart from its private detail, and the report takes only the fixed text and the OS error number. The user reads it before saving, and Syncmax sends it nowhere. The log on the device does hold names. | V in `crates/app/tests/notices.rs`, with a real log full of names, and in `crates/app/src/logfile.rs`. | D37 |

## Member lists (D61)

| # | Risk | Countermeasure | Confidence | Status |
|---|---|---|---|---|
| 23 | A device brings strangers into a folder, or changes what another knows | A list is read only from a device paired for that folder, adds to that folder only, and never changes a known device. Accepted: a listed device syncs like a paired one, so it gets the files. Whoever is in a folder can let others in, which pairing already allowed. At most 64 devices, 128 KiB and 10 s a list | V in `crates/daemon/src/members.rs` and `crates/app/tests/members.rs`. Not fuzzed | 0.2.30 |
| 24 | A member removes others to take a folder over, or sends a removal from the far future | Accepted for the first: members have equal rights, and pairing again or a new share undoes it. Times over a day ahead are ignored | V for the times in `crates/daemon/src/members.rs` | 0.2.31 |

## Before 1.0

- External review of the crypto design and the pairing flow.
- Fuzzing has run for at least a week of CPU time on every decoder.
- Reproducible release builds.

## Reporting a problem

The repository is public since 2026-12-17, but GitHub's private
vulnerability reporting is not turned on yet (V: the repo's API said
`enabled: false`, 2026-12-17). Until it is, report problems to the
maintainer directly. Please do not open a public issue for a security bug.
