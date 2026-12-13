# Sync app landscape

What exists today, what each app does well, and where all of them fall short.
Researched 2026-12-14. Hands-on results for the tools we could run are in
[hands-on.md](hands-on.md).

Every claim carries a label:

- **V** (verified): checked this session, in a cited source or by running the tool.
- **A** (assumed): believed, not checked. Check it before building on it.
- **U** (unknown): not checked and no basis to guess.

## The three jobs

"Sync" covers three different jobs. No app does all three well on every platform.

1. **Keep folders the same** on several devices (Syncthing, Dropbox).
2. **Send a file once** to another device (AirDrop, LocalSend).
3. **Make devices feel like one system**: clipboard, notifications, phone files
   on the PC (Phone Link, KDE Connect).

## The map: 10 kinds of tool

### Cloud drives

| App | Free tier | Strength | Weakness |
|---|---|---|---|
| Google Drive | 15 GB, shared with Gmail and Photos (V, [1]) | Collaboration, Android built in | Conflict handling rated "Limited" (V, [2]). No end-to-end encryption for consumers (A). No Linux client (A) |
| OneDrive | 5 GB (V, [1]) | Files On-Demand built into Windows (A) | No official Linux client (A). Shares quota with Outlook (V, [1]) |
| Dropbox | 2 GB (V, [3]), 3 devices on Basic (A, third-party only [4]) | Mature, fast block-level sync (A) | Smallest free tier. Over-quota accounts lose least recently changed files after notice (V, [3]) |
| iCloud Drive | 5 GB (V, [1]) | Seamless across Apple devices | No Android app (A) |
| Box | 10 GB (A) | Business features | 250 MB file limit on free plan (A) |
| pCloud | Up to 10 GB, earned by tasks (V, [1]) | Lifetime plans | Encryption is a paid add-on (A) |
| MEGA | 20 GB, end-to-end encrypted (V, [1]) | Largest free tier | Transfer limits interrupt big downloads (V, [1]) |

### Encrypted clouds

| App | Free tier | Strength | Weakness |
|---|---|---|---|
| Proton Drive | 1 to 5 GB, sources conflict (V, [1]) | End-to-end encryption, privacy brand | Linux got only a CLI in mid-2026, GUI expected end of 2026 (V, [5]) |
| Sync.com | 5 GB (V, [1]) | End-to-end encryption by default | No Linux client (A) |
| Tresorit | Small (A) | Strong security, business focus | Expensive (A) |
| Filen | 10 GB (A) | Encrypted, cheap | Young company (A) |
| Internxt | Small (A) | Open-source clients (A) | Small company (A) |

### Self-hosted clouds

| App | Strength | Weakness |
|---|---|---|
| Nextcloud | Huge feature set (V, [6]) | Heavier and slower than Seafile (V, [6]). You run and patch a server |
| Seafile | Fast and light (V, [6]) | Fewer features (V, [6]) |
| ownCloud Infinite Scale, OpenCloud | Modern Go rewrite (A) | Small community after the 2025 fork (A) |
| Sync-in | Newer, simple (A) | Unproven (U) |

### Peer-to-peer sync

| App | Strength | Weakness |
|---|---|---|
| Syncthing 2.2.0 | Open source, no account, no cloud, delta sync (V, ran it) | Both devices must be online at once. No iOS app. Official Android app archived Dec 2024, partly over Play Store policy (V, [7]). Encrypted "untrusted device" mode still marked beta (V, [8]) |
| Syncthing-Fork (Android) | Keeps Syncthing alive on Android, new maintainers, F-Droid builds of 2.1.x in 2026 (V, [9]) | Play Protect flagged v2.1.1.0 as harmful in June 2026 (V, forum title [9]). Battery complaints on v2 (A) |
| Mobius Sync (iOS) | Only Syncthing client on iPhone | Closed source. Free tier syncs 20 MB; unlimited is a one-time purchase, about USD 4.99 (V, [10]). Cannot browse a big folder without downloading it (V, from a user review cited in the earlier turn) |
| Resilio Sync | Fast, selective sync, placeholder files (A) | Closed source. Home Pro is a one-time USD 59.99 (A, third-party [11]). Reported acquired by Nasuni in March 2026 (A, single source [11]) |
| Ouisync | Rust, open source, "blind" peers store encrypted data they cannot read (V, [12]) | Beta; small project; license listed as MPL-2.0 in one place and GPL-3.0 in another (V, [12]) |
| Syncspirit | Syncthing-compatible client in C++ (A) | Early stage (A) |

### Power tools

| App | Strength | Weakness |
|---|---|---|
| rclone 1.76.1 | Talks to 70+ storage backends (A); bisync gives two-way sync (V, ran it) | No delta: a small edit re-uploads the whole file (V, ran it). Open 2026 bug reports on bisync conflict handling (V, [13]) |
| rsync | Delta transfer, everywhere on Unix (A) | One-way only. No native Windows build (A) |
| Unison 2.54.0 | True two-way sync with delta transfer (V, ran it) | Leaves conflicts unresolved in batch mode (V, ran it). Two hosts at a time. No mobile app |
| FreeFileSync | Free GUI, scheduled jobs (A) | Not on winget (V, searched). Not continuous on mobile |
| GoodSync | Polished, many backends (A) | Paid (A) |
| Mutagen | Real-time sync for developers and containers (A) | Narrow audience (A) |

### Phone sync engines

| App | Strength | Weakness |
|---|---|---|
| FolderSync | Android sync engine for many clouds and protocols, Tasker hooks, Wi-Fi rules; v4.17.0 on 23 Nov 2026 (V, earlier turn [14]). Now also ships Windows and CLI builds (V, winget lists `TacitDynamics.FolderSync` 2.17.0) | Schedule-based. Phone-to-cloud, not phone-to-PC direct |
| Autosync (MetaCtrl) | One app per cloud, simple (A) | Separate app per provider (A) |

### Photo backup

The most common phone sync job is photos. We missed this kind in the earlier turn.

| App | Strength | Weakness |
|---|---|---|
| Google Photos, iCloud Photos | Built in, automatic | Lock-in; counts against small free quotas (V, [1]) |
| Immich | Self-hosted Google Photos replacement (A) | You run a server (A) |
| Ente Photos | End-to-end encrypted photo cloud (A) | Photos only (A) |

### Phone and PC companions

| App | Strength | Weakness |
|---|---|---|
| Phone Link | Calls, texts, notifications on Windows (V, earlier turn) | Features differ by phone OS; far behind Apple's own Continuity (V, earlier turn) |
| Sefirah | Open source; whole phone storage inside File Explorer; no Microsoft account (V, earlier turn) | Windows and Android only; Linux beta Flatpak; no iPhone (V, earlier turn) |
| KDE Connect, GSConnect, Valent | Open source, Linux-first, also Windows and Android (A) | iPhone app is limited (A) |
| AirDroid | Remote control and transfer (A) | Freemium; routes through its cloud (A) |
| Intel Unison | Was free and polished | Discontinued; stopped working after 30 June 2025 (V, [15]) |

### Quick send

| App | Strength | Weakness |
|---|---|---|
| AirDrop | Instant between Apple devices | Apple only, except the new Quick Share bridge (V, below) |
| Quick Share | Built into Android and Windows; Google made it work with AirDrop and is widening it to more Android phones in 2026 (V, earlier turn [16]) | Send only, no sync |
| LocalSend | Open source, every platform, LAN (A) | LAN only (A) |
| PairDrop | Works in a browser (A) | Browser tab must stay open (A) |
| croc | Encrypted send over a relay from the command line (A) | Command line only |
| Warpinator, Taildrop | LAN send for Mint users / Tailscale users (A) | Tied to their ecosystems (A) |

### Related projects to learn from

| Project | Why it matters |
|---|---|
| Spacedrive | Rust file manager with P2P sync; paused for funding in 2025, then announced a v3 "local-first data engine" in March 2026 with no stable tag yet (V, [17]). Shows how hard and expensive this space is |
| Cryptomator | Encrypts a folder before any cloud sees it (A). Same idea as our cloud peer |
| restic, Kopia | Encrypted, deduplicated chunk stores on dumb storage (A). Our cloud format borrows their pack design |
| iroh 1.0 | Rust library: dial a device by public key, QUIC, hole punching with relay fallback; 1.0 shipped June 2026 (V, [18]) |
| Apache OpenDAL | Rust library: one API for 50+ storage services including Google Drive, OneDrive, Dropbox, S3 and WebDAV (V, [19]) |

## Gaps every app leaves

Each gap below is something Syncmax can fix. The plan maps each one to a
feature: [syncmax-plan.md](../plans/syncmax-plan.md).

1. **Both devices online, or trust a cloud company.** Peer-to-peer tools need
   both devices awake at once. Cloud drives read your files. Using a cloud you
   already pay for as an encrypted, blind relay exists only in beta form
   (Ouisync blind peers, Syncthing untrusted devices) (V, [8], [12]).
2. **The iPhone is second class.** Every open-source sync engine lacks an
   official iOS app. The one Syncthing client is closed and paid (V, [10]).
3. **Android kills sync engines.** Android 15 caps `dataSync` foreground services
   at 6 hours per 24 hours (V, [20]). The official Syncthing Android app gave up
   (V, [7]).
4. **Conflicts are dumped on the user.** Tools rename a file and stop. Unison
   skips the conflict entirely in batch mode; rclone bisync has open conflict
   bugs (V, hands-on and [13]).
5. **Deletes are final by default.** With default settings, none of the three
   tools we ran kept a recoverable copy of a deleted file (V, hands-on).
6. **Small edits re-upload whole files** on cloud paths (V, hands-on for rclone).
7. **Many small files are slow over cloud APIs** because each file is its own
   request (V, hands-on).
8. **Files on demand is cloud-only.** Peer-to-peer tools need a full copy on
   every device; only cloud drives and Resilio show placeholders (A).
9. **Three apps for three jobs**, and companion apps vanish (Intel Unison) (V, [15]).
10. **Platform holes everywhere**: Proton on Linux, Sefirah on iPhone, iCloud on
    Android, Syncthing on iPhone (V, sources above).

## Sources

1. TechRepublic, best free cloud storage 2026: https://www.techrepublic.com/article/news-best-free-cloud-storage-2026/ ; Cloudwards free cloud storage: https://www.cloudwards.net/free-cloud-storage/
2. Tom's Guide, best cloud storage 2026: https://www.tomsguide.com/best-picks/best-cloud-storage
3. Dropbox Help, exceeding storage on Basic: https://help.dropbox.com/storage-space/over-quota
4. The Droid Guy, Dropbox free limit: https://thedroidguy.com/dropbox-free-storage-device-limit-1290790
5. OMG! Ubuntu, Proton Drive Linux client: https://www.omgubuntu.co.uk/2026/06/proton-drive-linux-client
6. DEV, Nextcloud vs Seafile: https://dev.to/selfhostingsh/nextcloud-vs-seafile-which-file-server-wins-534
7. syncthing-android repository (archived): https://github.com/syncthing/syncthing-android ; It's FOSS: https://itsfoss.com/news/syncthing-android-app-no-more/
8. Syncthing docs, untrusted devices: https://docs.syncthing.net/users/untrusted.html
9. F-Droid, Syncthing-Fork: https://f-droid.org/en/packages/com.github.catfriend1.syncthingfork ; Syncthing forum, Android: https://forum.syncthing.net/c/support/android/14
10. App Store, Mobius Sync: https://apps.apple.com/us/app/id1539203216
11. Gappsy, Resilio Sync: https://gappsy.com/tools/resilio-sync/
12. Ouisync FAQ: https://github.com/equalitie/ouisync-app/wiki/Frequently-Asked-Questions ; LinuxLinks: https://www.linuxlinks.com/ouisync-secure-peer-to-peer-file-synchronization/
13. rclone forum, bisync winner not copied: https://forum.rclone.org/t/bisync-does-not-copy-the-winner-file-to-the-loser-site/53768
14. FolderSync changelog: https://foldersync.io/changelog
15. Dell, Intel Unison end of service: https://www.dell.com/support/kbdoc/en-us/000337603/intel-unison-end-of-service-announcement
16. gHacks, Quick Share works with AirDrop: https://www.ghacks.net/2025/11/21/google-makes-quick-share-work-with-airdrop-and-apple-wasnt-involved-in-this/
17. Spacedrive v3 launch: https://spacedrive.com/blog/spacedrive-v3-launch ; AlternativeTo: https://alternativeto.net/news/2025/3/spacedrive-pauses-development-due-to-funding-challenges
18. iroh 1.0 announcement: https://iroh.computer/blog/v1 ; docs: https://docs.rs/crate/iroh/latest
19. Apache OpenDAL: https://opendal.apache.org/core
20. Android developers, foreground service timeouts: https://developer.android.com/develop/background-work/services/fgs/timeout
