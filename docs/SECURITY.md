# Security

Syncmax is not built yet. This file is the threat model the design must meet.
Each risk is labeled **verified**, **assumed** or **unknown** by how sure we are
the countermeasure works; today every countermeasure is a design, so all are
**assumed** until a test or review proves them. Status says where the work stands.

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
| 1 | Cloud reads files | Chunks and metadata encrypted with per-folder keys before upload (ARCHITECTURE: Data model) | assumed | design |
| 2 | Cloud learns which known files a user has | Chunk ids are BLAKE3 keyed with a per-folder key, so they cannot be matched against public files | assumed | design |
| 3 | Cloud sees file sizes and counts | Chunks packed into ~8 MiB packs; pack sizes still leak totals. Accepted: we hide names and contents, not volume | assumed | accepted risk |
| 4 | Cloud forges, replays or rolls back changes | Every log segment signed by its device; version vectors and per-device sequence numbers detect gaps and rollback; devices remember the highest sequence seen | assumed | design |
| 5 | Cloud or relay adds a device | Membership log entries must be signed by an existing member; pairing uses a PAKE over an authenticated channel | assumed | design |
| 6 | Network attacker | QUIC with TLS 1.3, peers authenticated by their key (iroh) | assumed | design |
| 7 | Key theft from disk | Keys in the OS key store (DPAPI, Keychain, Android Keystore, Secret Service) | assumed | design |
| 8 | Removed device reads new data | Folder key rotation on removal; old data it holds stays readable, and the UI says so | assumed | design |
| 9 | Path traversal or bad names from a peer | Paths normalized and checked to stay inside the folder before any write; reserved names held back | assumed | design |
| 10 | Parser crashes or memory bugs | Rust; every decoder of untrusted input fuzzed in CI | assumed | design |
| 11 | Sync bug deletes data | History of every replaced or deleted version for 30 days; mass-change guard; simulator checks "no version lost" | assumed | design |
| 12 | Bad dependency | `cargo-deny` and `cargo-audit` in CI; pinned lockfile; minimal dependency list reviewed per release | assumed | design |
| 13 | Lost recovery phrase | Without it and without any device, data is gone. By design: no backdoor. The setup flow makes the user confirm they saved it | assumed | design |
| 14 | Relay sees metadata (who talks to whom) | Accepted for relayed connections; LAN and direct connections skip the relay | unknown how much hole punching avoids it in practice; M1 measures | accepted risk |

## Before 1.0

- External review of the crypto design and the pairing flow.
- Fuzzing has run for at least a week of CPU time on every decoder.
- Reproducible release builds.

## Reporting a problem

Until the repository is public, report problems to the maintainer directly.
After that, use GitHub's private vulnerability reporting on the repository.
Please do not open a public issue for a security bug.
