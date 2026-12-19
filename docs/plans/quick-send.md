# Quick send and clipboard (0.4)

The user asked that text, images and any file move between their devices
from where they are: Share in the gallery, right-click on the PC, and the
clipboard when they turn it on (2026-12-19). They moved this to 0.4 from
M5 (0.7) and M8 (1.0). Share links that open in a browser stay in 0.7
with M5's second half. Nothing here is built yet.

Labels: V verified (how), A assumed, U unknown.

## What exists (V, read in the code on 2026-12-19)

- The Android manifest declares only the launcher intent, so Syncmax is
  not in the share sheet.
- No send path: devices sync folders only. Pairing and the iroh links
  exist, so a send can ride the same connection.

## What the user gets

| From | How | Lands on the other device |
|---|---|---|
| Android gallery, Files, any app | Share, then Syncmax, then pick the device | Files: `Documents/Syncmax/Received` (the default folder, app-settings.md). Text and links: a notification with Copy and Open |
| Windows Explorer | Right-click, "Send with Syncmax" | Same |
| Syncmax itself | A Send button: pick files, or paste text | Same |
| Clipboard (off by default) | Copy on one device | Paste on the other |

Several files in one share go as one send. A send resumes after a
network drop (M5's done-when). The receiver can turn off "accept from
my devices without asking"; it is on by default, since only paired
devices can send (A: the same trust as folder sync).

## Clipboard limits (A: from Android's privacy changes; check before building)

- Since Android 10 an app in the background cannot read the clipboard.
  So phone to PC needs an action: a quick-settings tile, a notification
  button, or Share on the copied text. PC to phone can be automatic.
- Since Android 13 the phone shows a toast when an app reads it.
- Windows can watch the clipboard while Syncmax runs in the tray.
- Passwords: password managers mark a copy as sensitive
  (`EXTRA_IS_SENSITIVE` on Android, an exclusion format on Windows).
  Syncmax never sends those.
- Text and images only at first; files go through Share instead.

## Engine and protocol

- A send is a one-off transfer, not a folder: new message kinds on the
  existing link, chunks and hashes as in sync, so a resend after a drop
  skips what arrived (A: reuse fits; check against `crates/net`).
- Received files are written like a sync write (temp file, then rename),
  never over an existing file: `photo.jpg` becomes `photo 2.jpg`.
- SECURITY.md gets rows for "a paired device floods sends" and "a
  clipboard copy carries a secret".

## Steps (each its own session, after Preview 1)

1. Protocol and engine: send and receive files and text between two
   paired devices, resume after a drop; tests first, then a two-device
   end-to-end test.
2. Android share target (`ACTION_SEND`, `ACTION_SEND_MULTIPLE`, any
   type) and the device picker; notifications for received text.
3. Windows right-click "Send with Syncmax" and the in-app Send button.
4. Clipboard sync, off by default, with the limits above.
