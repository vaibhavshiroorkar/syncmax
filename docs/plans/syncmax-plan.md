# Syncmax plan

One app that keeps your files the same on every device, sends a file to any
device in one tap, and makes your phone and computer feel like one system. It
works with no cloud, or with the cloud storage you already have, and that cloud
never sees your files.

Supporting docs: [landscape](../research/landscape.md) (what exists),
[hands-on](../research/hands-on.md) (what we measured),
[architecture](../ARCHITECTURE.md) (how it works),
[decisions](../DECISIONS.md) (why), [security](../SECURITY.md) (threat model).
Open work is tracked in [PENDING.md](../PENDING.md).

## Who it is for first

People with mixed devices (for example a Windows PC, an Android phone and maybe
a Mac or iPhone) who today juggle three or four apps: Syncthing or Drive for
folders, LocalSend or Quick Share to send, Phone Link or KDE Connect for the
phone. They care about privacy and hate losing files. The first 20 to 100 users
are the developer, friends and early adopters from r/selfhosted, r/Syncthing
and r/DataHoarder (assumed: these communities ask for exactly the gaps below).

## What Syncmax does better: the gaps, one by one

| Gap today (see landscape) | Who has it | Syncmax answer |
|---|---|---|
| Both devices must be online at once | Syncthing, Resilio, Unison, LocalSend | **Cloud peer**: any storage you already have becomes an encrypted, always-on member of the group |
| The cloud reads your files | Google Drive, OneDrive, Dropbox, iCloud | End-to-end encryption of contents and names; the cloud stores only sealed packs |
| iPhone is second class | Syncthing (no iOS app), KDE Connect, Sefirah | iOS app from 1.0, Files app integration via File Provider, cloud peer so iOS's short background windows are enough |
| Android kills sync engines | Syncthing (official app archived) | WorkManager-first design that fits Android 15's 6-hour cap; big transfers only when the user starts them or the phone charges |
| Conflicts dumped on the user | Everyone; Unison skips them; rclone has bugs | Keep both versions, always; one Conflicts view with compare, keep mine/theirs/both, and text merge |
| Deleted files are gone | Syncthing, rclone, Unison defaults (measured) | 30-day history on by default, stored as chunks so it costs little |
| Small edit re-uploads the whole file | rclone (measured), most cloud APIs | Content-defined chunks: only changed chunks travel, to peers and to the cloud |
| Many small files crawl over cloud APIs | rclone (measured) | Packs: thousands of small files become a few big uploads |
| Renames re-transfer data | Cloud-path tools (measured) | Chunks already present are reused, so a rename moves only metadata |
| Files on demand only on cloud drives | Syncthing, Unison, rclone need full copies | Placeholders on Windows, macOS, iOS and Android, filled from the nearest device or the cloud |
| Three apps for three jobs, and companions die | Phone Link, Intel Unison (discontinued) | Sync, send and link in one app on one paired connection; open source, so it cannot be switched off |
| Lock-in to one cloud | iCloud, OneDrive | Works with Drive, OneDrive, Dropbox, S3, R2, B2, WebDAV, SFTP or a USB disk, and you can switch |
| Opaque status ("why didn't this sync?") | Most tools | Per-file "why" explainer and a plain-language activity feed |

## The qualities, as concrete rules

The request was flexible, modular, clean, scalable, efficient, secure,
seamless, fast "and anything else it should be". Each quality maps to rules a
reviewer can check:

| Quality | Rule |
|---|---|
| Never loses data | The seven rules in ARCHITECTURE ("Never lose a file"); a simulator proves them on millions of seeds |
| Secure and private | End-to-end encryption, no account, no server that can read anything; see SECURITY.md |
| Fast | LAN direct first; parallel multi-source pulls; chunk reuse; targets in ARCHITECTURE |
| Efficient | Only changed chunks travel; no polling loops; packs for cloud; bench numbers on every release |
| Battery-friendly | Phones sync in OS-scheduled windows; big transfers on Wi-Fi and charging by default |
| Seamless | QR pairing in under a minute; files appear in Explorer, Finder, Files and the Android picker; share-sheet send |
| Modular and clean | One Rust crate per job; transport and storage behind traits; UI never touches disk or network |
| Flexible | Any storage backend; per-folder rules (Wi-Fi only, selective sync, ignore patterns, read-only shares) |
| Scalable | 1 million files per folder; no central server, so more users cost us nothing |
| Transparent | Per-file "why" explainer, honest status, clear conflict and history views |
| Recoverable | Recovery phrase plus cloud peer restores everything on a new device |
| Cheap to run | USD 0 a month for the first users (D10) |
| Durable as a project | Open source (MIT, D9), documented formats, versioned protocol |
| Accessible | Screen reader labels, keyboard navigation, readable at large text sizes, from the first UI milestone |

## Non-goals for 1.0

- Real-time co-editing of documents (Google Docs territory).
- Selling storage. Users bring their own; a hosted option may come after 1.0.
- Calls and SMS from the PC (Phone Link territory, and iOS forbids most of it).
- Teams, admin consoles and permissions beyond "read-only share".
- A web app for browsing files (share links are the exception).
- A full file manager in the app. It adds (D34), deletes (D47), renames and
  moves files (D52) inside a synced folder. Copies, zips and files outside
  its folders stay with Explorer or the Files app (D24).
- Speaking AirDrop or Quick Share protocols; we hand off to the OS share sheet.

## Releases and features

| Release | Version | What users get |
|---|---|---|
| Preview 1 | 0.3 | Desktop folder sync (Windows first, then Linux, macOS), CLI and tray app, history, conflicts view, files list per folder, folder options (auto sync, direction, ignores, network rules; [folder-options.md](folder-options.md)), app settings and update notice ([app-settings.md](app-settings.md)) |
| Preview 1.1 | 0.4 | Quick send between own devices (share sheet, right-click, text, images, files) and clipboard sync, off by default ([quick-send.md](quick-send.md)); pairing, devices and archive ([pairing-and-backup.md](pairing-and-backup.md)); the 0.4 app settings ([app-settings.md](app-settings.md)). Crowded: may split |
| Preview 2 | 0.5 | Cloud peer on S3/R2/B2, WebDAV, Google Drive, OneDrive, Dropbox; Android app |
| Preview 3 | 0.7 | Share links that open in a browser; Windows and Android files on demand |
| Beta | 0.9 | iOS and macOS apps with File Provider; recovery phrase restore |
| 1.0 | 1.0.0 | Device link basics (Android notifications on PC, browse phone from PC), security review done |

## Milestones

Each milestone is small enough to verify on its own. "Done when" is the test.
Sizes assume one developer working with Claude: S is about a week, M two to
three weeks, L four to six (assumed; the M1 spikes refine them).

| # | Milestone | Size | Done when |
|---|---|---|---|
| M0 | Research, bench harness, plan | done | This document, the bench results and the decision log are committed and tagged v0.1.0 |
| M1 | Spikes to settle the risky choices | M | Each spike has a measured result in DECISIONS.md: (a) iroh direct-connection rate between home Wi-Fi and mobile data, 20 tries; (b) FastCDC + BLAKE3 speed and edit locality on the bench dataset, chunk sizes chosen; (c) OpenDAL writing packs to Google Drive, OneDrive and R2; (d) flutter_rust_bridge app with a Rust call on Windows and Android. Spike (e), iOS memory, moved to M7 (D14) |
| M2 | Core engine, desktop to desktop | done, gaps in PENDING | Two Windows machines (or two instances) sync over iroh; Syncmax passes all six bench scenarios with targets met; simulator runs 1 million seeds with no invariant broken |
| M3 | Cloud peer | L | Two devices that are never online together converge through R2, WebDAV and Google Drive; GC never deletes a chunk a device still needs (simulator) |
| M4 | Desktop app and Android app | done on the emulator; tester check waits | Tray app on Windows; Android app with WorkManager and SAF folders; pairing by QR; a non-technical tester sets up phone and PC sync in under 3 minutes |
| M5 | Quick send | M | Share sheet and right-click send between own devices, and clipboard sync (0.4, [quick-send.md](quick-send.md)); share link opens and decrypts in a browser (0.7); resumes after a network drop |
| M6 | Files on demand, Windows and Android | L | Placeholders in Explorer hydrate on open from a peer or the cloud; Android picker shows Syncmax folders |
| M7 | Apple platforms | L | Spike (e) first: Rust core memory inside an iOS File Provider extension, built on a macOS runner (`spikes/ios_fileprovider`, D14). Then iOS and macOS apps with File Provider; iPhone photo folder syncs to the PC through the cloud peer overnight |
| M8 | Device link basics | M | Android notifications on the PC, browse phone storage from the PC |
| M9 | Beta and 1.0 | M | 20+ beta users for 4 weeks with zero data-loss reports; security review findings fixed; v1.0.0 tagged |

## How success is measured

- **Bench**: Syncmax meets every target in ARCHITECTURE "Performance targets"
  and beats every measured competitor on wire bytes for edits, renames and
  cloud sync of small files. Numbers come from `lab/`, the same harness used on
  the competitors.
- **Safety**: zero invariant violations across the simulator's seeds in CI;
  zero data-loss reports in beta.
- **Setup**: pairing a phone and a PC takes under 3 minutes for a first-time user.
- **Battery**: Android idle drain from Syncmax under 1% a day (assumed target;
  measured with Battery Historian in M4).
- **Cost**: still USD 0 a month at 100 users.

## Risks

| Risk | Likelihood | Effect | Mitigation |
|---|---|---|---|
| Scope: "all in one" is huge for a small team | High | Nothing ships | Strict order: folder sync first, every milestone usable on its own, device link last |
| iOS background limits | High | iPhone sync feels slow | Cloud peer absorbs it; honest "last synced" status; File Provider for on-demand |
| Play Store policy (Syncthing's official app quit partly over it) | Medium | Android distribution blocked | SAF instead of all-files access; F-Droid and GitHub releases as a fallback |
| Custom sync engine bugs lose data | Medium | Trust destroyed | History on by default, simulator, crash tests, mass-change guard, long beta |
| Crypto design mistake | Low to medium | Privacy broken | Standard constructions only (D7), external review before 1.0 |
| iroh hole punching weaker than reported | Medium | Relay cost and latency | Measure in M1; relay on free VM; transport behind a trait (D5) |
| OpenDAL gaps for consumer clouds | Medium | Fewer backends at launch | Start with S3 and WebDAV, which cover R2, B2, Nextcloud and most NAS; librclone as runner-up |
| Free built-ins improve (Quick Share plus AirDrop, OneDrive) | High | Send feature matters less | Lead with what built-ins cannot do: cross-ecosystem encrypted sync and history |
| Single maintainer burnout or funding (Spacedrive paused in 2025) | Medium | Project stalls | Small scope per release, open source, optional paid hosted cloud peer after 1.0 to fund work |
| iOS and macOS need a Mac to build and test | High | Apple milestones slip | GitHub's free macOS runners for builds (D10); a real iPhone needed for M7 testing |

## Open questions for the user

None of these block M1. Defaults are in brackets.

1. License [MIT, D9; decided 2026-12-17].
2. Approve the unavoidable costs in D10 when their milestone arrives [ask at M4
   for Google Play, M7 for Apple].
3. Public GitHub repository now or at Preview 1 [at Preview 1].
4. Which phone and computers to test on first [the developer's Windows PC and
   Android phone].
