# Pending work

Open tasks, decisions and follow-ups. Finished items move to the Unreleased
section of [CHANGELOG.md](CHANGELOG.md). Milestones are defined in
[plans/syncmax-plan.md](plans/syncmax-plan.md).

## Waiting on the user

1. **Confirm the license** (MPL-2.0 proposed, D9 in DECISIONS.md).
2. **Remote repository**: none yet, so nothing is pushed. Create a private
   GitHub repo now, or a public one at Preview 1?
3. **Test devices**: which Android phone (and iPhone, if any) to use from M1.

## M1: spikes (next)

Each spike ends with a measured result written into DECISIONS.md.

- [ ] (a) iroh: direct-connection rate between home Wi-Fi and mobile data,
      20 attempts; relay fallback works. Needs a second device on another network.
- [ ] (b) FastCDC + BLAKE3: throughput on the bench dataset; wire bytes for the
      4 KiB edit at chunk averages of 16, 32, 64 KiB. Pick sizes.
- [ ] (c) OpenDAL: write and list packs on R2 (free tier), WebDAV, Google Drive
      and OneDrive. Note rate limits.
- [ ] (d) Install Flutter; flutter_rust_bridge hello app calling Rust on
      Windows and Android.
- [ ] (e) iOS File Provider extension with the Rust core linked; peak memory,
      built on a GitHub macOS runner.

## Bench follow-ups (suggestions, not started)

- Diagnose Syncthing's slow times (192 s first sync, 92 s reconnect): try the
  default file watcher, a single connection per device, and Defender exclusions.
  Until then its times are marked assumed in research/hands-on.md.
- Add a network-shaping option (latency, loss) so times reflect real links.
- Repeat each run 3 times and report the median; today each number is one run.
- Add FreeFileSync and croc adapters if they prove scriptable.
- Add a Syncmax adapter in M2.

## Later milestones

M2 to M9 as listed in the plan. Break each into tasks here when it starts.
