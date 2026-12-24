# App settings: the standard options a sync app needs

The user asked for the general options that are standard in a sync app
(2026-12-19). Per-folder options are in
[folder-options.md](folder-options.md); this plan covers the app and the
device as a whole. Built so far: the Settings page with G1, G3, G11 and
G15 (D32, 2026-12-22), G4 (D33, 2026-12-22), G9 (D36, 2026-12-23), and G5 and G10 (D37, 2026-12-24). "What exists" below is as of 2026-12-19.

Labels: V verified (how), A assumed, U unknown.

## What exists (V, read in the code on 2026-12-19)

- **No settings screen.** `app/lib/src/ui/` has home, setup, pairing,
  history and conflicts pages only.
- **Device name** is asked once at setup (`set_up(name, port)` in
  `app/rust/src/api/app.rs`) and cannot be changed later.
- **No device list.** The bridge has no call to list, rename or remove
  paired devices. SECURITY.md threat 8 plans folder key rotation when a
  device is removed (design only, not built).
- **Theme** follows the system; there is no switch. Strings are English
  only, kept in `app/lib/src/words.dart`.
- **Windows tray**: closing the window keeps Syncmax running in the
  notification area (`app/lib/src/tray.dart`).
- **No** start-at-login, notifications, update check, about page, license
  list, log export, or cloud-storage screen in the app (the cloud peer
  works from the CLI only).

## What other sync apps offer (A: from their settings screens as known;
not re-checked this session)

Syncthing, Resilio Sync, Dropbox, OneDrive and LocalSend all have most of
these: device name, start at login, tray behaviour, notifications,
bandwidth limits, network discovery and relay switches, a default folder
location, a minimum free disk space, theme, language, about and version,
update checks, and a way to get logs for a bug report. Syncthing and
Resilio also list paired devices with "remove".

## The settings, grouped

| # | Group | Settings | Size (A) | Notes |
|---|---|---|---|---|
| G1 | This device | Rename; show its device ID; port | S | |
| G2 | Devices | List paired devices with type icon (phone, laptop...), last seen and shared folders; rename locally; remove | M to L | Remove must rotate folder keys (SECURITY.md threat 8): security work, tests first |
| G3 | Appearance | Theme (system, light, dark); follows the OS text size | S | Large text is in the plan's "Accessible" row |
| G4 | Startup and tray | Start with Windows; start minimised to tray; close to tray or quit | S | Moved here from folder-options 3e |
| G5 | Notifications | On or off per kind: new conflict, folder error, mass-change guard pause, first sync done | S to M | Moved here from folder-options 3f. Windows toasts and Android notifications |
| G6 | Network | Upload and download limits; LAN only (no relay); local discovery on or off | M | Bandwidth moved here from folder-options 3g. Relays: the own `iroh-relay` (D-log) |
| G7 | Phone and battery | Defaults for new folders: Wi-Fi only, not on metered data, only while charging; ask to skip battery optimisation | S to M | Per-folder overrides are folder-options 3b |
| G8 | Storage | Change the default location for new folders; stop syncing below a minimum free disk space; default history days | M | Free-space stop protects data: engine change, simulator test first |
| G9 | Updates and about | Version, "what's new" (CHANGELOG), open source licenses (Flutter's license page); a daily check of GitHub Releases with a notification and a home-screen banner; skip a version; turn the check off | S to M | The check is the app's only call to a server the user does not run: the privacy statement (G11) says so. Android users may still update through Obtainium |
| G10 | Help and diagnostics | Open the log folder; export a diagnostic bundle with keys and paths removed; link to report a bug | S to M | The bundle must never carry keys (SECURITY.md) |
| G11 | Privacy | A plain statement: no telemetry, no account | S | Nothing to switch off; say so |
| G12 | Language | English first; strings already sit in `words.dart` | M | Translations later |
| G13 | Cloud storage | Add, check and remove a cloud peer (R2, WebDAV, Drive, OneDrive) in the app | L | The plan puts cloud providers in Preview 2 (0.5) |
| G14 | Recovery phrase | Show and confirm the phrase; restore a device from it | L | The plan puts this in Beta (0.9) |
| G15 | Reset | Leave all folders (files stay); erase this device's Syncmax data | S | Confirm twice; files on disk are never deleted |
| G16 | In-app update | One tap: download, verify the signature, install. Android: hand the APK to the system installer ("install unknown apps" permission; the user confirms). Windows: download, verify, swap on restart | M to L | Needs a release signing key the app pins (SECURITY.md row 19), a real Android signing key (an update must carry the same key), and a Windows package. Packaging and updater are costly to reverse: run the tech-decision skill first |

## Default folder: Documents/Syncmax (the user's call, 2026-12-19)

New folders go under `Documents/Syncmax/<folder name>` on the PC and the
phone, so all of Syncmax sits in one place people know. Preview 1; G8
later lets the user pick another parent.

- **Windows**: the Documents known folder (`FOLDERID_Documents`), not a
  hardcoded `%USERPROFILE%\Documents`. If Documents lives inside
  OneDrive (Known Folder Move) or another sync tool's folder, use
  `%USERPROFILE%\Syncmax` and say why: two sync tools on the same files
  fight over them (A: the usual advice for Syncthing and Dropbox; not
  tested here).
- **Android**: the app cannot read a folder the user has not granted
  (SAF), so it opens the system picker already at `Documents/Syncmax`
  (`EXTRA_INITIAL_URI`, used today with `primary:Documents`) and the
  user taps "Use this folder" once. V (D26, Android 14 emulator,
  2026-12-19): the app makes `Documents/Syncmax` first with a plain
  `mkdirs`, no storage permission, on Android 11 and later; on Android
  10 the picker opens at Documents and its "new folder" button does it.
- The folder picker stays: "Choose another folder" next to the default.

## Where they fit

One Settings screen, opened from the home screen's app bar and from the
tray menu, with the groups above as sections (DESIGN: same family look).
Folder settings stay on each folder card.

Proposed releases:

- **Preview 1 (0.3)**: the default folder above, G1, G3, G4, G5, G9 (with the update notice), G10,
  G11, G15, and G2 without
  key rotation (list and rename only; "remove" waits for rotation).
- **0.4**: G2 remove with key rotation, G6, G7, G8, G16 (after the
  signing keys and the Windows package).
- **0.4 also**: G13 (moved up from Preview 2 at the user's wish,
  2026-12-19; see [pairing-and-backup.md](pairing-and-backup.md)).
- **Beta (0.9)**: G14 and G12.

The user accepted this split on 2026-12-19, and asked for the update
notice and the in-app update (G9, G16) the same day.

## Order

After the folder-options steps (they share the home screen app bar):

1. Settings screen with G1, G3, G4, G9, G11, G15.
2. Notifications (G5) and diagnostics (G10).
3. Devices list (G2), then remove with key rotation (tests first).
4. Network, phone and storage (G6, G7, G8).
5. In-app update (G16): release signing, Android signing key, Windows
   package, then the updater.
