# Decision log

Dated decisions and why. Newest first. Labels: V verified, A assumed,
U unknown (see [research/landscape.md](research/landscape.md)). Facts with a
source link were checked on 2026-12-14.

Each comparison writes the criteria down before the options, so the criteria
cannot bend to fit a favorite.

---

## 2026-12-14 D10: Cost model for the first users: USD 0 a month

**Decided**: run nothing that costs money until the user approves it.

- Users bring their own storage for the cloud peer (Google Drive, OneDrive,
  Dropbox, R2, B2, a NAS). Syncmax stores nothing, so storage cost is zero and
  scales with users at no cost to us.
- One `iroh-relay` on Oracle Cloud Always Free. Reports from July 2026 say the
  Arm allowance was halved to about 2 OCPU and 12 GB RAM; Oracle's docs still
  show the old 4 and 24 (V, sources conflict:
  [InfoQ](https://infoq.com/news/2026/07/oracle-cloud-free-tier-limits/),
  [Oracle](https://docs.oracle.com/iaas/Content/FreeTier/resourceref.htm)).
  Either is far more than a relay needs. Outbound traffic: 10 TB a month (A).
- Website and docs on GitHub Pages. CI on GitHub Actions, free for public repos
  including standard macOS runners (V,
  [GitHub docs](https://docs.github.com/en/billing/reference/actions-runner-pricing)).

**When free runs out**: relays carry only connections that fail hole punching
(about 10% by secondary reports (A)). If the Oracle VM is reclaimed or traffic
passes 10 TB, the fallback is a second free relay elsewhere, then a small paid VPS
(about USD 5 a month (A)), which needs the user's approval.

**Costs that cannot be avoided, waiting for approval** (prices A, check before paying):

| Item | Cost | Needed for |
|---|---|---|
| Apple Developer Program | About USD 99 a year | Any iOS release, macOS notarization |
| Google Play developer account | About USD 25 once | Play Store (F-Droid and GitHub releases are free) |
| Windows code signing | Free via SignPath for open source (A), else about USD 10 a month | No SmartScreen warning on install |
| External security audit | Thousands of USD (A) | Before 1.0 if users store sensitive data |

---

## 2026-12-14 D9: License: MPL-2.0 (proposed, user to confirm)

**Criteria**: open source so users can trust the encryption claims; allowed in
the Apple App Store; lets the project sell an optional hosted service later.

| Option | Open source | App Store | Keeps improvements open |
|---|---|---|---|
| MPL-2.0 | yes | Works: Syncthing ships under it (A) | Per file |
| GPL-3.0 | yes | Conflicts with App Store terms, as in the VLC case (A) | Whole program |
| AGPL-3.0 | yes | Same App Store conflict (A) | Whole program and network use |
| Apache-2.0 / MIT | yes | Works (A) | No |
| Closed source | no | Works | n/a; hurts trust for an encryption product |

**Pick**: MPL-2.0. **Runner-up**: Apache-2.0. **Would change if**: the user
wants a closed commercial product, or wants anyone who forks it to publish
everything (then GPL plus a separate App Store build).

---

## 2026-12-14 D8: Local index: SQLite

**Pick**: SQLite in WAL mode through `rusqlite`. Proven on every platform;
Syncthing 2.x moved its database to SQLite (V: `db/sqlite` facility in
`syncthing serve --help` of v2.2.0). **Runner-up**: `redb` (pure Rust, A).
**Would change if**: the M2 scale test cannot hit 1 million files under 200 MB.

---

## 2026-12-14 D7: Cryptography: standard constructions only

**Decided**: no home-made primitives. Ed25519 for signatures, HPKE (RFC 9180)
with X25519 to wrap folder keys, XChaCha20-Poly1305 for chunks and metadata,
keyed BLAKE3 for chunk ids, SPAKE2 for pairing, all from audited RustCrypto or
`blake3` crates (A, audit status to check per crate in M1). Syncthing's
untrusted-device mode uses a similar set: XChaCha20-Poly1305 and AES-SIV (V,
[Syncthing docs](https://docs.syncthing.net/users/untrusted.html)).

---

## 2026-12-14 D6: Storage access: Apache OpenDAL

**Criteria**: Rust native (no second runtime on phones); covers Google Drive,
OneDrive, Dropbox, S3 and WebDAV; Apache or MIT license; active.

| Option | Rust native | Providers | License | Active |
|---|---|---|---|---|
| Apache OpenDAL | yes (V) | 50+, including gdrive, onedrive, dropbox, s3, webdav (V, [docs](https://opendal.apache.org/core)) | Apache-2.0 (A) | 0.59.x on docs.rs (V) |
| librclone (rclone as a library) | no, adds a Go runtime (A) | 70+ (A) | MIT (A) | v1.76.1 (V, installed) |
| Our own code per provider | yes | Only what we write | ours | n/a |

**Pick**: OpenDAL. **Runner-up**: librclone on desktop only, for providers
OpenDAL lacks. **Would change if**: the M1 spike finds OpenDAL's Google Drive or
OneDrive support too thin (it was "being worked on" in an old 0.38 README (V)).

---

## 2026-12-14 D5: Networking: iroh

**Criteria**: dial a device by key, not IP; hole punching plus relay fallback;
relay we can self-host for free; Rust; stable API; mobile bindings.

| Option | Dial by key | NAT traversal | Self-host relay | Stable | Mobile |
|---|---|---|---|---|---|
| iroh 1.0 | yes (V) | QUIC hole punching, relay fallback (V) | `iroh-relay` 1.0.0 crate (V) | 1.0 in June 2026, 1.0.3 now (V, [docs.rs](https://docs.rs/crate/iroh/latest)) | Swift and Kotlin bindings (V) |
| rust-libp2p | yes (A) | DCUtR hole punching plus relays (A) | yes (A) | mature, larger API (A) | works, heavier (A) |
| quinn plus our own relay and discovery | we build it | we build it | yes | quinn is mature (A) | yes |
| Embedded Tailscale (tsnet) | yes (A) | very good (A) | needs Headscale (A) | yes (A) | Go runtime (A) |

**Pick**: iroh. **Runner-up**: rust-libp2p. **Would change if**: the M1 spike
measures direct-connection success well under 80% on real home and mobile
networks, or relay costs at that rate break the USD 0 budget.

---

## 2026-12-14 D4: UI: Flutter for all five platforms, native code only for OS hooks

**Criteria (weight)**: one UI codebase for Windows, macOS, Linux, Android and
iOS (high); mature on mobile (high); clean bridge to a Rust core (high); native
extensions still possible for File Provider and Android services (must); small
team learning cost (medium); binary size (low).

| Option | One codebase | Mobile maturity | Rust bridge | Native hooks | Notes |
|---|---|---|---|---|---|
| Flutter + flutter_rust_bridge | yes (A) | "production-ready" in 2026 comparisons (A, secondary) | FRB 2.12.0 stable, Flutter Favorite (V, [pub.dev](https://pub.dev/packages/flutter_rust_bridge)) | yes, platform channels (A) | RustDesk ships this combination on all platforms (A, secondary [DeepWiki](https://deepwiki.com/rustdesk/rustdesk)). LocalSend is Flutter (A) |
| Compose Multiplatform + UniFFI | yes (A) | iOS stable since 1.8.0, May 2025 (V, [JetBrains](https://blog.jetbrains.com/kotlin/2025/05/compose-multiplatform-1-8-0-released-compose-multiplatform-for-ios-is-stable-and-production-ready/)) | UniFFI 0.32, used in Firefox (V); KMP via Gobley (A) | yes | Desktop runs on the JVM, heavier at idle (A) |
| Tauri 2 | yes | mobile still maturing, some plugins desktop-only (A, secondary) | native Rust | Swift/Kotlin plugins (A) | Smallest binaries (A) |
| Native UI per platform | no, 4 or 5 UIs | best | UniFFI | best | Too much work for a small team |
| Web UI served by the daemon (simplest) | yes on desktop | poor | n/a | no | What Syncthing does (V, ran it) |

**Pick**: Flutter + flutter_rust_bridge. **Runner-up**: Compose Multiplatform.
**Would change if**: the M1 spike shows FRB or Flutter desktop tray support
blocking on iOS or Windows. Flutter is not installed on the dev machine yet
(V); that is setup, not a blocker.

---

## 2026-12-14 D3: Build a new Rust core instead of wrapping an existing engine

**Prior art first.** The closest projects are Syncthing (P2P engine) and Ouisync
(P2P with blind encrypted peers).

**Criteria (weight)**: sync without both devices online, using storage the user
already has (must); runs inside an iOS File Provider extension's memory limit
(high); full control of the never-lose-data rules (high); time to a first
usable version (medium); open license that works in app stores (must);
maintained in the last 6 months (must).

| Option | Offline peers via user's storage | iOS extension | Data-safety control | Time to v1 | License | Maintained |
|---|---|---|---|---|---|---|
| Wrap Syncthing (simplest) | Partly: needs an always-on encrypted node, mode still beta (V); cannot use Drive or Dropbox as a peer (A) | Go runtime in a memory-capped extension (U) | Upstream's rules; we patch (A) | Fastest | MPL-2.0 (A) | v2.2.0, Dec 2026 (V) |
| Fork Ouisync | Blind peers yes, but a running node, not dumb storage (A) | Rust (A) | Partly | Medium | MPL-2.0 or GPL-3.0, sources conflict (V) | Last push 2025-07 per one listing (V) |
| New Rust core on iroh, OpenDAL, FastCDC, BLAKE3 | Yes, by design | Rust, no GC; to measure in M1 | Full | Slowest | MPL-2.0 (D9) | Libraries active (V, D5, D6) |
| New Go core | Yes | GC memory risk in the extension (A) | Full | Slow | Any | n/a |

**Pick**: new Rust core. Syncmax's main gap-fillers (cloud peer on dumb
storage, files on demand, iPhone) are exactly what the existing engines lack.
We reuse libraries (iroh, OpenDAL, fastcdc, blake3, rusqlite), Syncthing's
proven ideas (sequence-based index exchange, folder marker, block reuse on
rename), restic's pack format and Ouisync's blind-peer idea.

**Runner-up**: wrap Syncthing for desktop and Android.

**Would change if**: M2 takes more than twice its estimate, or the M1 spike
shows a Rust core cannot stay under the iOS extension limit either. Then ship
the Syncthing wrapper first and keep the cloud peer as a separate layer.

---

## 2026-12-14 D2: Bench method: one machine, real sockets, one byte counter

Each simulated device is a separate folder and a separate tool instance.
All traffic goes through a loopback TCP proxy that counts bytes, so "bytes on
the wire" means the same for every tool. Syncthing scans are triggered through
its API instead of waiting for its 10-second watcher delay. Limits: loopback
has no latency or packet loss, so times show CPU and protocol overhead, not
internet speed. Details: [research/hands-on.md](research/hands-on.md).

---

## 2026-12-14 D1: Scope: all three jobs in one app, phone first, folder sync shipped first

**Decided**: Syncmax covers keeping folders the same, sending a file once, and
linking devices, on Windows, macOS, Linux, Android and iOS. The phone is a
first-class device, not an add-on. Folder sync ships first because the other
two jobs reuse its pairing, transport and encryption.

**Why**: the user asked for "the best possible app in one". The research shows
every existing tool covers one or two of these jobs and leaves platform holes
(see [research/landscape.md](research/landscape.md), Gaps).
