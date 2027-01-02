# Decision log

Dated decisions and why. Newest first. Labels: V verified, A assumed,
U unknown (see [research/landscape.md](research/landscape.md)). Facts with a
source link were checked on 2026-12-14.

Each comparison writes the criteria down before the options, so the criteria
cannot bend to fit a favorite.

---

## 2027-01-02 D62. Taking a device out of a folder

The user, asked about removing a person: "Build it".

**Decision** (V: `crates/daemon/src/members.rs`, `crates/app/tests/members.rs`).

- Anyone in the folder can take a device out, as anyone can let one in.
  The removal travels with the member lists. Every device then refuses the
  one taken out and passes the news on.
- Each joining and each removal has a time. The later counts, in whatever
  order they arrive. So an old list brings nobody back, and pairing again
  does. A removal always gets a time after the joining it ends.
- The device taken out is told, and then stops sharing that folder. Its
  files stay. It hears nothing else: no names of others.
- Lists are now `syncmax/members/2`, since 0.2.30 would read a removal as
  a new member.

**Why no new folder key.** Direct links check the device, not the key
(D61), so a new key would change nothing there. Only cloud stores need it.
With a cloud store on the folder, Remove refuses and says to start a new
share (SECURITY.md row 8).

**Limits**

- A device that has not heard, or is older than 0.2.31, still syncs with
  the one taken out, and so passes files both ways.
- The one taken out can remove others too, at any device that has not
  heard. Lists have no owner, so nothing ranks one member over another.
  Against someone hostile, start a new share without them.
- A removal more than a day ahead of a device's clock is ignored there.
- A file announced only by the device taken out, and not fetched yet, stays
  listed as arriving (A: the same as for a device that never comes back).

---

## 2027-01-02 D61. Devices in a folder tell each other who is in it

The user: "multiple users can sync to a common place if they have the
code". Chosen: one code per person, each works once. A shared code would
give the folder to anyone who gets hold of it. Several devices could join
before this, but all synced through the one that showed the codes.

**Decision** (V: `crates/daemon/src/members.rs`, `crates/app/tests/members.rs`).

- The device that dials a link also asks who else is in the folder, over
  `syncmax/members/1`. Both sides send the folder's devices: id, name and
  address. No key and no other folder.
- A list is taken only from a device paired for that folder. It adds
  devices to that folder, and never changes a known one. A listed device
  then syncs like a paired one: direct links check the device, not the
  folder key.
- News goes on at once to devices that can be dialed. A phone asks on each
  connection, and every 10 minutes while connected.
- Of two PCs the smaller id dials, as in pairing. A phone always dials.
- A bounded run (a phone's background sync) ends once it has waited for
  the others and every device that is there has everything.

**No signatures.** The plan had a signed membership log. The link already
proves which device speaks, and whoever has a folder can pair others with
it anyway, so a signature would only prove who invited. Removing a device
and lists in cloud storage still need it (SECURITY.md rows 5 and 8).

**Limits**

- Two phones cannot connect to each other. They sync through a PC.
- Devices must reach each other directly, so in practice on one network
  (relays are off).
- A device that left stays on the others' lists, and a newcomer learns it
  too. It does no harm but keeps being dialed.
- An address learned is not updated when it changes, as with pairing.
- A cloud store takes in new devices at the next start.
- A hostile member could list wrong addresses. Devices then send
  connection attempts there, but no data: the key check fails. At most 64
  devices a folder.

---

## 2027-01-02 D60. An activity log on every device

The user: "history should have full audit log right? including like rename
and stuff?" History only kept replaced and deleted versions.

**Decision** (V: `crates/index/src/activity.rs`, `sim/tests/activity.rs`).

- Each device logs what it records in a folder's index, in the same write
  as the file's entry. Scans, peers and the app all pass there. Nothing new
  travels, so older versions do not matter.
- A rename is a new file and a delete. Two such rows with the same content,
  by the same device, within two minutes, become one "moved" row.
- Pairings come from config.json, which now keeps when each folder was
  paired.
- It keeps 90 days, and at most 20,000 rows a folder.

**Limits**

- The time is when this device recorded the change, not when it was made.
- A restore reads "restored" on the device where it was done, "added" or
  "changed" on the others.
- `syncmax history restore` on the command line also reads "added": the
  next scan finds that file like any other.
- Renaming an empty file or an empty folder shows as a delete and an add:
  they all have the same content.
- Copying a file and deleting the first within two minutes reads as a move.
- "Remove from this device" is not logged: the folder itself stays as it is.

**Cost** (V: measured 2027-01-02, release build, 20,000 new files): 0.02 ms
a file in the index, on top of 0.03 ms.

---

## 2027-01-02 D59. The PC can get a folder from the phone

The user: "syncmax pc should have the ability to connect to a mobile folder
instead of always making phone connect to PC".

**Decision** (V: `crates/app/tests/default_folder.rs`).

- The PC's pairing page has two choices: "Share a PC folder" and "Get a
  phone folder". The second shows a code that asks for a folder. The
  protocol had this from the start (`Offer::Take`); only the app did not.
- The PC still shows the code and the phone still scans it. Android stops
  background listeners, so a phone only dials.
- The device that scans picks the folder in a sheet, one that syncs or a
  new one. It asks also when there is only one folder: a scanned code must
  not share anything by itself.
- The folder goes in a new one under Documents/Syncmax, as in D26.

A phone on 0.2.27 or older does not ask: it shares its only folder, or
fails with "name the folder to share" if it has several.

---

## 2027-01-02 D58. A taken name gets a number

The user: "syncmax should be ready to rename like (1) (2) etc if two files
with same name". Added files had this already (D34). D52 refused.

**Decision** (V: `sim/tests/moves.rs`, `crates/app/tests/moves.rs`).

- Rename, move and New folder take the first free name: `photo (2).jpg`,
  then `(3)`. A folder's number goes last: `v1.2 (2)`. Nothing is replaced,
  and two folders are not merged.
- The second item gets (2), as in Explorer and as added files do, not (1).
- What counts as taken is as in D52, also other capital letters and files
  that are still on their way.
- The app says so: "Renamed a.jpg to b (2).jpg, as b.jpg is taken."
- Still refused: a rename that changes capital letters only, and one where
  the number it would get is the one it has.
- "Keep both" and a restore on the command line use the same form.

**Not changed**: two edits of one file at the same time. The copy keeps the
device and time in its name (rule 4), so you can tell whose it is. A second
such copy keeps its old number form, since older versions know a conflict
copy by it.

---

## 2027-01-02 D57. Empty folders sync

The user asked whether folders sync too, and then for the empty ones to.
D52 had left them out. This replaces that part of it.

**Decision** (V: `sim/tests/folders.rs`, `crates/app/tests/moves.rs`,
`crates/index/tests/list.rs`, and random seeds with `--dir-ops`).

- An empty folder is an ordinary index entry of zero bytes, at
  `<folder>/.syncmax-folder`. So it has versions, deletes and conflicts as
  a file has, and the protocol and the cloud format stay as they are.
- This version never writes that file. It makes or removes the folder.
- An older version writes it as a file, which makes the folder there too.
  Once that device is updated, the next scan removes the file. V: a script
  ran the real 0.2.24 command line program against this version,
  2027-01-02.
- A scan gives an entry to every folder that holds no file. The entry stays
  while files come and go, so a folder that was made outlasts its last
  file. A folder that came with its files still goes with the last one.
- A folder that holds only ignored files gets no entry. If it did, one
  deleted elsewhere would come back from a device with such files.
- If one device has a file and another an empty folder of the same name,
  the folder goes: only the file has bytes to lose.
- Not solved here: a folder with files in it and a file of the same name.
- These entries are in no file list, search or count, and the mass-change
  guard (rule 5) does not count them.

**Found by the random seeds** (2027-01-02): folders and files of one name
made devices answer each other for ever: those with the file ended the
folder, another one brought it back. Now every device that knows the file
ends the folder. V: three of those seeds are a test in
`sim/tests/folders.rs`.

**Checked** (V, 2027-01-02): 1,220 seeds with folder changes on the final
code, no failure: with moves, removes and app actions, with ignore and
direction changes, and with a cloud store. The real Windows and Android
apps made and deleted empty folders on each side, on the emulator
(`app/e2e/run.sh`). Not tried: a real phone (U).

**Rejected**:

- A new kind of entry in the protocol. Older versions would not know it,
  so an empty folder would reach only updated devices.
- A real marker file in every empty folder. The user would see it, and a
  folder with a hidden file in it is not empty to other programs.

---

## 2027-01-02 D56. The path is always on the Files page

The user: "I don't like the UI moving around". The path row was only in
subfolders, so the whole page moved down by its height on the way in, and
up on the way out.

**Decision** (V: `app/test/files_test.dart`, PC and phone, and
`app/test/files_arrange_test.dart`): the path row is always there. At the
folder's top it is the folder's name alone. "Move to..." does the same.

**Rejected**:

- An empty gap at the top: it looks like something is missing.
- The path in the title's place: long paths do not fit beside the buttons.

**Cost**: one row less for the list at the folder's top, where the title
says the same name.

---

## 2026-12-31 D55. A folder tree on the PC

The last part of the file explorer the user asked for (D51, D52): "On the
PC, a tree of folders on the left", as cloud drives have.

**Decision** (V: `app/test/files_tree_test.dart`,
`crates/app/tests/files.rs`, `crates/app/tests/moves.rs`, and the real
Windows app in `app/integration_test/tree_app_test.dart`, 2026-12-31).

- The tree is on the left of the Files page, from a window width of 900 px.
  Phones have none: the path at the top does that job there.
- A click on a name shows that folder. The arrow opens and closes a folder
  in the tree and leaves the list alone.
- The way to the folder shown is always opened, also when you got there
  through the list.
- On a PC the Files page is now one page for all its folders. Before, each
  folder was a page of its own, and a tree would slide away with every
  click. Back still goes up a level, then leaves. Phones keep a page per
  folder, which Android's Back gesture expects.
- A search and a selection end when you go to another folder. The page
  remembers how far each folder was scrolled.
- `App::list_dirs` answers all open folders in one look at the index, so
  one answer never holds a renamed folder twice. It is asked only when the
  folder's status changes, after a change made on the page, or when a
  folder is opened.
- Cost (V, a throwaway program on this PC, 2026-12-31, index in memory):
  365 folders of 300 photos take about 50 ms with their arrows, and 3,000
  folders of 2 files 70 to 120 ms.

**Rejected**:

- Taking the folders from `list_files`: with other orders than by name it
  reads every file of a folder, and it needs a call per open folder.
- Loading the whole tree at once: a folder may hold very many folders, and
  most are never opened.
- Dropping files onto the tree: not asked for, noted in PENDING.

---

## 2026-12-30 D54. The Android file has one name in every release

The user asked why Download for Android opens GitHub instead of downloading.
GitHub has a fixed link to a file of the latest release, but only by its
name, and the APK's name held the version.

**Decision**: from 0.2.22 on, the APK of a release is
`syncmax-android-arm64.apk`, as the Windows file already has a fixed name
(D42). The README and the site link to it.

- The app's update check looks for a name that ends in `.apk`, so older
  versions find it too (V: `Release.fits` in `app/lib/src/updates.dart`).
- Obtainium takes the version from the release's tag and the file by its
  ending (A: not tried with the new name). The name keeps `arm64`, for
  anyone who filters on that.

**Rejected**: a second copy of the APK under a fixed name. Obtainium would
then find two files and ask which one.

---

## 2026-12-30 D53. Opening Syncmax twice on Windows

The user opened Syncmax while it was running and saw "Syncmax cannot start:
... is in use by a running daemon or command". Closing the window leaves it
in the notification area (D33), so opening it again is normal use. The lock
on the home did its job. Nothing asked first whether Syncmax was open.

**Decision** (V: `scripts/check_start.py`, which failed on 0.2.21).

- The Windows runner asks before Flutter starts
  (`app/windows/runner/single_start.cpp`). A named mutex for the home says
  whether another Syncmax has it.
- If so, this start hands on its right to bring a window to the front, asks
  the other one to show its window, and ends.
- A Syncmax that is quitting still answers. So this start waits up to 5 s
  for the other one to end, and opens as usual if it does.
- A start at sign-in (`--minimised`) ends without showing anything.
- If the other one does not answer for 10 s, a message says to end it in
  Task Manager.
- The names hold a hash of `SYNCMAX_HOME`, so a test with a home of its own
  never finds the installed Syncmax.
- The lock stays. It is what keeps the `syncmax` command and the app apart.

**Rejected**:

- A plugin for this: about 100 lines of Windows calls do it, and a plugin
  runs only once Flutter has started, so a window could flash.
- Finding the window by its class and title: every Flutter app has the same
  class.

---

## 2026-12-30 D52. New folder, rename and move

These were a non-goal of 1.0 (D24, D34). The user said yes to them on
2026-12-30, after picking several files and the path (D51).

**The danger**: to the other devices a move is two changes, a new file and a
delete. If only the delete arrives, the move is a loss there.

**Decision** (V: `sim/tests/moves.rs`, `crates/app/tests/moves.rs`, and
random seeds with `--move-ops`).

- The engine first looks for everything that could stop the new file, and
  refuses the whole request if it finds one. Nothing has moved by then. It
  refuses when a file:
  - is not on this device, changed since the last scan, or is ignored
    here;
  - has a newer version from another device waiting;
  - would get a name that is ignored, taken, or that Windows cannot store.
    (Changed by D58: a taken name gets a number.)
- A name counts as taken if it differs in capital letters only, also from
  a file that is removed from this device or still on its way.
- A Receive only folder refuses all three: its changes reach nobody.
- A folder moves in one step on the disk, with its ignored files and empty
  folders. The index follows: all new files first, then all deletes, as a
  scan does it. The others then build the new files from the old ones, so
  no file data is sent.
- A crash in between leaves what a move in Explorer leaves. The next scan
  records it.
- If the disk refuses one item of several, that one stays and the app says
  why. The rest move.
- Sync still knows files only. A new folder is made on this device, and the
  others get it with its first file. The last scan notes the empty ones,
  so the Files page can list them. (Changed by D57: empty folders sync.)
- The mass-change guard (rule 5) is unchanged. A rename of a folder with 50
  or more files that is over a quarter of the synced folder makes the
  other devices ask first.

**Found by the random seeds** (2026-12-30): a conflict that came twice, with
its copy removed from this device in between, made a version of that copy
that no device had. That bug was older than this change. V: the test
`a_conflict_that_comes_again_leaves_a_removed_copy_alone` failed before the
fix.

**Checked** (V, 2026-12-30): 2,700 seeds with moves and 500 without them, no
failure. Eight of the engine's checks were each switched off once, and a
simulator test failed each time.

**By hand** (V, 2026-12-30, the emulator): a folder made, a file and a
folder renamed, a taken name refused, and a folder with two photos moved
into another, with the same bytes after. The app's file system self-test
passed all 16 checks there. Not tried: a real phone (U).

**Rejected**:

- A "moved" message in the protocol. It would save nothing, as no file data
  is sent now, and older versions would not know it.
- Syncing empty folders. The index would need a second kind of entry, for a
  case that ends with the first file.
- A rename that changes capital letters only. On most disks both names are
  one file, so other devices could not tell the new file from the deleted
  one. Rename twice instead.

**Would change if**: people ask for empty folders on every device. They did,
see D57.

---

## 2026-12-30 D51. Pick several files, and a path to go up

The user asked for easier navigation, "like cloud drives have", and chose
these two first (2026-12-30).

**Decision** (V: `app/test/files_select_test.dart`, `app/test/files_test.dart`).

- There is no select mode to turn on: the page is in it while something is
  picked. A long press on a phone, a Ctrl or Shift click on a PC, or Select
  in a menu picks the first item.
- Only what is listed can be picked. A new search or order ends the
  selection, and a file that goes drops out of it. So Delete never takes
  something out of sight. Select all first loads the rest of the list.
- Files still on their way here cannot be picked, as they have no menu.
- Remove takes the picked items that are here, Download those that are not.
  Both, and Delete, send all paths in one call, which the engine already
  took (D47). A refusal brings the selection back.
- Share takes up to 100 files. One Android message holds about 1 MB for
  the whole app, and each address goes into it several times (A). A folder
  cannot be shared.
- The path stands above the list and does not scroll away. Each level is a
  page of its own, so a tap on the path closes the pages above that level.

**By hand** (V, 2026-12-30, the release APK on the emulator): two photos
picked, shared and deleted, with both copies in History. 100 photos with
names of about 100 letters opened the share sheet, and 101 were refused.
The path went up two levels in one tap. Not tried: a real phone, an app
that takes all 100, and a mouse on the PC (U).

**Rejected**: a long press that opens the menu, as before, with Select in
it. Every gallery and file app on Android selects on a long press.

**Would change if**: people pick more than 100 files to share often. Then
share them as one zip, or in rounds.

---

## 2026-12-30 D50. Write and draw only what changed

An idle folder wrote its status file 4 times a second. Each write read every
file of the index for a hash, and ended with a forced write to the disk. The
engine was polled 20 times a second, and each poll asked the database what
there is to do. The screen drew itself again every second.

**Decision** (V: `crates/app/tests/idle.rs`, `app/test/idle_test.dart`).

- The folder's thread still looks 4 times a second, but writes the status
  only when it says something new. Its time and byte counts alone are not
  new. It also writes every 30 s, so those do not get old.
- "Sync now" and the phone's background job wait for a status from after
  they began, and for the other device to be quiet for 1.5 s. So they ask
  for one write, and turning quiet counts as new.
- The engine keeps what it read from the index until SQLite's count of
  changed rows moves. A folder's engine is the only writer of its index.
  Debug builds read it again and compare, at every status.
- The daemon polls the engine after an event, a scan or a call, and again
  while a poll sends or changes something. Else once a second, as a net:
  the same state gives the same answer.
- The app looks at the folders once a second as before. It draws only if a
  folder's `mark`, a hash over all of its state, is different. After an
  action of the user it always draws.

**Options**

| Option | Verdict |
|---|---|
| (a) Look and draw less often | No: progress and changes show later |
| (b) Keep the status in memory, no file | No: `syncmax status` and the bench read the file from outside |
| **(c) Same looks, act only on news** | Chosen: as quick as before, and idle costs little |

**Tests that must fail** (V, 2026-12-29): before the change, both tests
failed: 18 status writes in 4 s, and 5 draws in 5 s with nothing new.
Nothing needs the timed polls: with all of them off, in a scratch change,
every daemon, app and CLI test passed (V, 2026-12-30). Random seeds with
every mode, and the index read again at each status: 3,150 runs, no failure.

**Measured** (V, 2026-12-30, the daemon alone on Windows, 15 s, one run
each):

| | 0.2.18 | 0.2.19 |
|---|---|---|
| CPU, folder of 10,000 files | 1.02 s | 0.02 s |
| CPU, folder of 1 file | 0.33 s | 0.02 s |
| Disk writes | 55 to 57 | 0 |

Syncing is as fast (V, same day, two daemons on this PC, two runs each). A
first sync of 1,500 small files and one of 200 MB took 13.2 and 13.7 s
before, 12.9 and 11.9 s now. A new file shows on the other side after 0.33 s
in all four.

The whole app, open and idle, one small folder (V, same day, release builds):

| | 0.2.18 | 0.2.19 |
|---|---|---|
| Emulator, 30 s: CPU | 1.94 s, 1.85 s | 0.56 s |
| of it, the folder's thread | 0.99 s | 0.26 s |
| of it, drawing (main and raster threads) | 0.75 s | 0.16 s |
| Windows, 20 s, two runs: CPU | 0.56 s, 0.20 s | 0.25 s, 0.16 s |
| Windows, 20 s: disk writes | 72, 73 | 0 |

The emulator translates ARM code, so a phone's numbers differ (U).

**Would change if**: a phone still uses much battery with Syncmax open. Next
would be the tries to reach a device that is away, every few seconds.

---

## 2026-12-29 D49. The website stays on GitHub Pages and publishes with each release

The user asked for one formula for Readmax, Syncmax and Notemax.

**Decision**: the site goes online with each release, never on a plain push,
so it matches the version people can download. The user said yes on
2026-12-29. Host: GitHub Pages, as for Readmax.

| Option | Verdict |
|---|---|
| **(a) GitHub Pages** | Kept: set up, free for public repos, no token. Soft limit 100 GB a month, 1 GB a site (V) |
| (b) Cloudflare Pages | Works too: static requests are free and unlimited, 25 MiB a file (V). Needs a token in GitHub or a publish from this PC |
| (c) Cloudflare Workers | What Cloudflare advises for new sites (V). More than two plain pages need |

**What would change this**: a need for our own HTTP headers, server code, or
traffic near 100 GB a month.

Sources, read 2026-12-29: GitHub's "GitHub Pages limits"; Cloudflare's Pages
"Limits", "Pricing" and overview pages.

---

## 2026-12-29 D48. A folder with nothing to do leaves the disk alone

The folder's thread polls the engine 20 times a second. Each poll read the
marker (rule 6) before it looked for work. On Android that goes through
the storage provider.

**Decision** (V: `sim/tests/idle.rs`, `crates/app/tests/missing_folder.rs`).

- The engine first decides from the index alone. It reads the marker just
  before the first change of a poll, so the check is closer to the change
  than before.
- The daemon looks at the folder every 5 s, so its page still shows soon
  that a drive is gone or back. Before, that showed at once.
- A file whose device is away is put together from local copies once. The
  next try waits for a connected device or a change of the local index.
  Before, each poll made and deleted a temp file for each such file.

**Options**

| Option | Verdict |
|---|---|
| (a) Poll less often | No: every sync gets slower, and idle reads stay |
| (b) Remember the marker for some seconds | No: a change could then go into a folder that is gone |
| **(c) Read it only before a change** | Chosen: no idle reads, and a stronger check |

**Tests that must fail** (V, 2026-12-29, in a scratch copy): without the
check before a change, both `rule_6` tests in `idle.rs` fail; without the
look every 5 s, `missing_folder.rs` fails. Random seeds with every mode:
5,250 runs, no failure.

**Measured** (V, 2026-12-29, release APKs on the emulator, app open, one
folder of about 20 files, 40 s, one run each):

| | 0.2.17 | 0.2.18 |
|---|---|---|
| Marker reads | 623 | 8 |
| CPU of the storage provider | 1.48 s | 0.02 s |
| CPU of Syncmax | 3.18 s | 2.47 s |

The emulator translates ARM code, so a phone's numbers differ (U). With
the app off the screen and background sync off, Android froze it: about
no CPU before the change either.

**Would change if**: a phone still uses much battery with Syncmax open.
Then the full scan every 30 s and the status file are next (see
[PENDING.md](PENDING.md)).

---

## 2026-12-28 D47. Two deletes: everywhere, and from this device only

The user asked for both (2026-12-28). This ends D24's "no delete".

**Decision** (V: `sim/tests/remove.rs`, `crates/app/tests/remove.rs`,
`app/test/files_remove_test.dart`).

- **Delete everywhere** is the delete the engine always knew: the file
  goes to History, and a tombstone goes out. Refused in Receive only.
- **Remove from this device** keeps the row and marks it as not here. The
  rules are in [ARCHITECTURE.md](ARCHITECTURE.md), "Files removed from one
  device". Refused in Send only, where nothing could bring it back.

**Options for the second one**

| Option | Verdict |
|---|---|
| (a) An ignore pattern per file, then delete the file | No: ignored files get no news of a delete or a new version, and the list of patterns grows with each file |
| (b) Remove at once, trust that the others have it | No: two devices that do it while apart lose the file |
| (c) Move it to History here | No: it frees no space |
| **(d) Ask a connected device first, then remove** | Chosen: safe without a central server. Cost: another device must be connected |

**What the simulator found.** At first a yes meant only "I hold these
bytes". Seed 95 then lost an edit: the other device had the same bytes
under an older version, and its next change did not replace this device's.
A yes now also means "I know your version". After that: 1,500 seeds
(1000 to 2499) with 5,484 crashes and 1,119 files brought back, no failure
(2026-12-28).

**Tests that must fail** (V, each piece taken out once, 2026-12-28): a
device that says yes while it removes the file itself; a scan that takes
the missing file for a delete; the mark written after the file is gone.
The last needed a new kind of crash in the simulator, one that ends the
program at that call (`MemFs::arm_kill`).

**Protocol**: still version 1. The hello says whether a device answers the
question, so an older one is never asked. A Syncmax older than 0.2.17
that opens this index stops with an error rather than send deletes (V: a
test in `crates/index`).

**By hand** (V, 2026-12-28: the Windows release build with the release
APK on the emulator). Removing on either side, downloading again (same
SHA-256), deleting a folder and restoring from History all worked. So
did the refusal to remove the last copy. With a 0.2.16 device as the
only other one, Remove was refused, Delete everywhere reached it, and
edits still synced. Not tried on a real phone (U).

**Would change if**: a cloud-only device needs it. Then the cloud peer has
to answer from its committed log.

---

## 2026-12-28 D46. Dropped files are copied, by our own Windows code

The user asked for drag and drop (2026-12-28).

**Decision** (V: `app/test/drop_test.dart`, `crates/app/tests/upload.rs`).
Files and folders dropped on the Files page go into the directory it
shows; dropped on a folder card, into the folder's top. They follow the
rules of Add files (D34). A dropped folder keeps its shape, without links
and without `.syncmax`. One that holds the synced folder is refused.
Rust lists the drop first, so a refusal writes nothing, and opens each
file when its turn comes.

The Windows side is `app/windows/runner/drop_target.cpp`. It offers a copy
only, never a move, so the source keeps its files.

**Why not a package** (V: source read, 2026-12-28): `desktop_drop` 0.8.4,
the newest that resolves with our `file_selector`, reads each path into a
260-character buffer while it gives Windows a limit of 520, so a longer
path writes past the end. It also leaves the allowed effects as they
came, a move among them. 0.9 is a rewrite but needs `cross_file` 0.4.

**Cost**: about 200 lines of C++ to keep, and a macOS or Linux app will
need its own part.

**Would change if**: `file_selector` moves to `cross_file` 0.4. Then look
at `desktop_drop` 0.9 or later again.

---

## 2026-12-28 D45. The files list follows its folder, with rings

The user asked (2026-12-28) for no manual refresh, for a placeholder with
a download circle for files on their way, and for it all to look smooth.

**Decision** (V: `app/test/files_live_test.dart`, `crates/index/tests/list.rs`,
`crates/app/tests/pause.rs`, frames drawn from the real page, and a 400 MB
file from a PC to the release APK on the emulator, 2026-12-28).
- The app already reads each folder's status once a second. That status
  has a hash over every file, so the page lists again only when the hash
  or a count changes, or while files come in. The Reload button is gone.
- `list_files` also lists new files the engine will apply but does not
  have yet (`local` false), where they will stand once here. Not deletes,
  changes held back, or anything in a Send only folder.
- `percent` is the share of a file's chunks that are here, read from the
  running download. Nothing in how files are fetched or applied changed.
- A ring fills with it, then fades into the thumbnail in the same place.
  New items ease in, removed ones ease out, tiles glide to new places.
  Lengths are those of docs/DESIGN.md; none move when the OS turns
  animations off.
- A thumbnail stays until its newer one is ready. Android cannot set the
  date of a received file, so the next scan finds another date and the
  thumbnail is read again; every photo blinked once on the emulator.
- While a page shows above the list (a photo, a menu) the list waits.

**Cost**: one listing a second while files come in, on the folder's
thread. It goes there as `Ev::Look`, which reads only; `Ev::Call` also
recounts the conflicts. Speed on the emulator (V, 2026-12-28, 8 s each,
two rounds): 489 and 533 KB/s with the page closed, 427 to 600 KB/s with
it open. The turning ring took about 60% of a core there, where the CPU
draws; on a phone the GPU does (A, not measured).

**Would change if**: a big first sync is slower with the page open (U).
Then list less often while many files come in.

---

## 2026-12-28 D44. A share saves at once when there is one folder

**Decision** (the user's choice, 2026-12-28; V: `app/test/share_test.dart`).
With exactly one folder, a share (D35) is copied into it without opening
Save to Syncmax. A message says what was added; a copy longer than 0.4 s
says so meanwhile. With several folders, or one that is Receive only, the
page asks as before. If the copy fails, the page opens and says why.

**Cost**: an accidental share cannot be backed out of; delete the files
instead.

**Would change if**: people share by accident often. Then add an Undo to
the "Added" message.

---

## 2026-12-26 D43. Camera, Gallery, Files: a real gallery

The user tried D41 on their phone (2026-12-26): Photos and Videos looked
like the file manager, and Files opened on the Syncmax folder. They asked
for Camera, then one Gallery for photos and videos, then Files on Recent.

**Decision** (V: `app/test/files_test.dart`, and by hand on the Android 14
emulator, 2026-12-26; replaces the sources and their order in D41).
- Gallery is Android's photo grid (`ACTION_PICK_IMAGES`), photos and
  videos together. Before Android 13 it is the file picker with only those.
- The grid hands over copies with a number for a name and no location.
  That number is the file's id in MediaStore, so Syncmax asks once to read
  photos and videos and then opens the original (same name and SHA-256, V).
  The id is not documented, so the sizes must match too. Without the
  permission the copy is added, with the number as its name.
- Files opens where the user last picked from. Choosing a folder to sync
  sets that place as well, so the first time after it Files starts in
  Downloads, newest first. Android has no way to ask for Recent (V: the
  source of its file picker, `picker/ActionHandler.java`), but keeps to it
  once the user picks something there.

**Cost**: three more permissions in the manifest (photos, videos, media
location). Syncmax reads only picked files with them.

**Would change if**: a phone's grid uses other ids. Then names turn into
numbers (U on a real phone, hand check 24).

---

## 2026-12-26 D42. A Windows download with each release

The user asked for a PC link in the published repo.

**Criteria** (A). It starts on a PC with nothing else installed. No admin
rights. No path of the build PC inside. The README link never goes stale.
No new tool to maintain.

**Decision** (V: the 0.2.13 zip, 2026-12-26, unzipped into an empty
folder and started with only Windows on its PATH: it opened, and loaded
the runtime from its own folder. Not tried on another PC).
- `scripts/build_windows.sh` builds the app and packs it as a zip with one
  `Syncmax` folder. It takes the same steps as `build_apk.sh` against
  local paths and old Rust libraries, and scans the result.
- The Visual C++ runtime files go next to the app: a fresh Windows has
  none.
- On a release the file is always `syncmax-windows-x64.zip`, so
  `releases/latest/download/` in the README finds the newest one. The
  `windows` in the name makes the update check tell PCs too (D36).
- To update, quit Syncmax and replace the folder. Settings live in
  `%APPDATA%\syncmax`, not in it.

**Rejected** for now: an installer or MSIX. Without a signing
certificate, which costs money, Windows warns about those as well. They
come with G16.

---

## 2026-12-26 D41. Choose where to add files from on a phone

The user asked for choices such as files and gallery (2026-12-26). Before,
Add files (D34) opened Android's file picker at once.

**Criteria** (A). The file that arrives is the file that was picked: same
bytes, same name. No permission the app does not already have.

**Decision** (V: 8 tests in `app/test`, and the 0.2.13 release APK on the
Android 14 emulator, 2026-12-26: two photos, one video and a photo taken
there arrived, the picked ones with the same SHA-256).
- Add files on a phone opens a sheet: Photos, Videos, Take a photo, Files.
  A PC still opens its file dialog at once.
- Photos and Videos open Android's file picker on its list of albums
  (Camera, Screenshots and so on), the newest first inside each. With no
  start page the picker opens the folder used last, and the camera folder
  itself is sorted by name, so the oldest come first (V, emulator).
- Take a photo starts the camera app, which writes into a file in
  Syncmax's cache through a `FileProvider`. The copy is deleted once it is
  open for the add, so it does not pile up. Android asks for the camera
  permission the first time: the QR scanner already puts it in the
  manifest, and Android then starts no camera app for Syncmax without it
  (V: a SecurityException on the emulator).
- Android can close Syncmax while another app is in front. What the user
  picked then goes to the "Save to Syncmax" page of a share (D35; V: with
  Syncmax killed while the camera was open, in a debug build).
- A Receive only folder says so before the sheet opens, so nobody takes a
  photo that is then refused.

**Rejected** (V, Android 14 emulator, 2026-12-26; one photo with a
location in it, compared by name and SHA-256):
- Android's photo picker (`ACTION_PICK_IMAGES`): `PXL_20261224_181500.jpg`
  arrived as `1000000781.jpg` with different bytes, since the picker
  removes the location.
- The phone's gallery app (`ACTION_PICK`): two photos arrived intact, but
  Google Photos 6.29 could not return a single one. It says "Error getting
  selected files" and reports a cancel, so Syncmax cannot even tell. Every
  phone maker has its own gallery app, so this would differ per phone.

**Would change if**: the file picker of a real phone does not open on the
albums (U, hand check 24).

---

## 2026-12-26 D40. Photos, text and Markdown shown in the app

The second part of "previews and better view of files" (D39).

**Criteria** (A). A look at a photo or a note needs no other app. The UI
still reads no disk itself (D24). A file from another device cannot run
anything or call home by being looked at. No library that is hard to
take out again.

**Decision** (V, tests, and by eye on the emulator and Windows,
2026-12-26: photos lying on their side, GIF, AVIF, a damaged photo, a
log of 527 KB, Markdown. U: a real phone, HEIC).
- `App::read_file(folder, path, limit)` reads the start of a file on the
  folder's own thread. It takes only a path the index has, so not a file
  outside the folder nor one of Syncmax's own.
- Photos: Flutter's own decoders and `InteractiveViewer`. The longer side
  is kept to 3072 pixels on a phone and 4096 on a PC, since three photos
  are in memory at once. What Flutter cannot decode (HEIC on Windows),
  or is over 100 MB, comes from the OS as a 2048 pixel thumbnail. An
  AVIF did on Windows (V, 2026-12-26).
- Swiping goes through the photos of the list in its order, and loads
  more of the list on the way.
- Text: the first 256 KB, in UTF-8, UTF-16 or else Latin-1. A file with a
  zero byte is not text.
- Markdown: the Dart team's `markdown` package parses it (BSD license, V, its
  LICENSE file); `app/lib/src/ui/markdown_view.dart` draws it in
  the app's own styles. Pictures show as their description, since loading
  one from the web tells its server that the note was opened. Only `http`
  and `https` links open: a `file:` link could start a program.
- Every other kind opens in its own app, as before; so do SVG, HTML and
  CSV. "Open in another app" is in each file's menu and in the viewer, and
  Share on a phone.
- On a PC, a click on a script such as a `.bat` handed it to Windows,
  which runs it. Now it shows the text.

**Rejected**: a Markdown widget package (A: they take their look from
`flutter/material`, and the app uses `material_ui`); editing text (Syncmax
is not an editor; the file's own app is one tap away).

**Would change if**: PDF and video come in, which need a library each
(tech-decision first, PENDING).

---

## 2026-12-26 D39. Thumbnails, order and search in the files list

The user asked for previews and a better view of files (2026-12-25).
This is the first of two parts; looking at a file inside the app is the
second (PENDING).

**Criteria** (A). A photo is found by its look, any file by a part of
its name. The list stays usable in a big folder. Nothing is written into
a synced folder. No new library if the OS can do it.

**Decision** (V, `crates/index/tests/list.rs`, `crates/app/tests/files.rs`,
`crates/app/src/thumb.rs`, `app/test/files_test.dart`; 2026-12-26 on the
Android 14 emulator and in the Windows app's page: a photo, a sideways
photo shown upright, a video, a damaged photo that keeps its icon, and a
search into a subfolder; on the emulator also the order and the tiles
after a restart. U: a real phone and a camera's photos, hand check 22).
- The OS makes the thumbnails: on Windows `StorageFile`'s, the ones
  Explorer shows, from its own cache; on Android the storage provider's
  small copy for a row, the photo itself scaled down for a tile, and a
  frame of a video. Syncmax keeps none on disk. Flutter's image cache
  holds the ones in view, keyed by path and modified time.
- A file without one shows an icon for its kind, picked by extension,
  and in a tile the extension below it.
- Four orders: name, newest, largest, type. Subfolders come first, by
  name. Names ignore case. This replaces point 5 of D24.
- A page is found by reading every short entry of the directory (path,
  size, time) and sorting what follows the cursor. The cursor is the last
  item's sort key, so a file that changes between two pages does not make
  the list repeat or skip others. V, release build, in-memory index,
  2026-12-26: 20,000 files in one directory took 14 ms.
- Search takes words in any order and any case, and looks in the whole
  path below the directory shown: "2026 beach" finds
  `Photos/2026/beach.jpg`. It reads every path below, 250 ms after the
  last key. V, same run: in a million files, 0.17 s with one match, 2.1 s
  when all match.
- The order and the look are app settings of this device, the same for
  every folder.
- On a tile, a long press or a right click opens the menu.

**Rejected**: making thumbnails in Rust (needs decoders for HEIC and
video, and a cache of our own); an index per order (four more indexes to
write on every change, for a list that sorts in milliseconds);
SQLite full-text search (it finds whole words or needs a trigram table
several times the size of the paths, A).

**Would change if**: folders of millions of files make a search feel slow
on a phone (U, not measured there).

---

## 2026-12-25 D38. Letting held changes through

**Criteria** (A). Rule 5 stays as strong as before there was a button. The
user can judge the changes before saying yes. A yes never covers changes
the user did not see, apart from a number so small that the guard would
not have asked.

**Decision** (V, the four `rule_5` tests in `sim/tests/rules.rs`, 2,000
simulator seeds in a release run on 2026-12-25 with none failed,
`crates/app/tests/approval.rs` with two real apps,
`app/test/approval_test.dart`; on the Android 14 emulator 2026-12-25,
paired with `syncmax run` on Windows: 60 of 80 files deleted on the PC
stayed on the phone until the yes, then went, and one restored from
History came back on both. U: the button in the running Windows app).
- A yes is a number: the changes on the page. `approve_guard(seen)` takes
  the smaller of that and what waits.
- It shrinks as the changes are applied. The guard measures only what is
  on top of it, with the limits of rule 5. So a small edit during an
  approved batch does not ask again, and another mass delete does.
- It is a count, not a list of files. If approved changes are swapped for
  the same number of others before they are applied, those pass (A: rare,
  since applying starts at once, and history keeps every version).
- It lives in memory. After a restart Syncmax asks about what is left.
- The page lists the first 500 files, deletes first; the counts cover all.
- Everything from other devices waits meanwhile, also new files, as
  before. The page says so.

**Found on the way** (V, a simulator test failed first): an approval
lasted until nothing at all was waiting. One slow download kept it open,
and a later delete of 60 files went through unasked.

**Rejected**: approving by file list (the list can be 100,000 long, and a
change to one listed file would need its own rule); remembering the yes
over a restart (a yes that outlives its page is easy to forget); an
"always allow" switch (it turns rule 5 off).

---

## 2026-12-24 D37. Notifications and diagnostics

**Criteria** (A). The user hears of trouble while Syncmax is out of
sight, on the phone also when only a background job ran. No news comes
twice. A bug report can be made public without a second look, since
GitHub issues are public.

**Decision** (V, `crates/app/tests/notices.rs` with two real apps and a
folder that goes missing, unit tests in `crates/app/src/notices.rs` and
`logfile.rs`, `app/test/notices_test.dart`; on the Android 14
emulator 2026-12-24: the permission asked, refused and then given in
Settings, one notice from a WorkManager job with the folder moved away
and none from the next job, a tap that opens the app, and the report
saved; a real toast from `crates/app/src/toast.rs` on Windows 11. U: a
toast's click, and toasts from the running Windows app, hand check 20).
- Rust decides what is news (`App::new_notices`), because an Android job
  runs without Flutter. `notices.json` in the home remembers, per folder
  ID, what was told, so a restart does not repeat it.
- Four kinds, each with a switch, all on: a new conflict (at most one
  notice per folder in 10 minutes), a folder that stopped, many changes
  held back by the guard, and a new folder's first sync. News of a kind
  that is off, or that came while the user looked at Syncmax, counts as
  told.
- On Windows a newer version found by the daily check is told too. The
  update switch governs it.
- Windows: toasts through the `windows` crate, from Rust. An app that is
  not packaged must register a name and icon under
  `HKCU\Software\Classes\AppUserModelId\dev.syncmax.syncmax`. A click
  opens the window while Syncmax runs.
- Android: one channel. Android 13 and later need a permission: the app
  asks once, when there is a folder to have news about. After that,
  Settings has a button.
- The log is `logs/syncmax.log` in the home, two files of 1 MiB. Each
  line has a fixed text, which the compiler checks is a literal, and
  after ` | ` a private detail.
- The diagnostic report is built from numbers, switches and fixed words.
  It takes the last 300 log lines without their details, and keeps the
  OS error number. The user reads it on a page, then saves or copies it.

**Found on the way** (V, the same test failed first): a folder missing at
start, such as an unplugged drive, kept every folder from syncing,
because the file watcher failed. Now that is logged, that folder stops by
itself (rule 6), and the others sync. A folder that comes back is
scanned every 30 s until the next start, not watched.

**Rejected**: removing private text from a full log with patterns (one
missed pattern leaks a name for good); the tray plugin's notifications
(they need a packaged WinUI 3 build, V in cnativeapi 0.6.3); one Android
channel per kind (a second set of switches next to ours).

---

## 2026-12-23 D36. About, licenses and the update check

**Criteria** (A). The user learns of a new version without looking for
it, on the phone and the PC. The check tells GitHub nothing about the
user, can be turned off, and never gets in the way of syncing. No new
dependency.

**Decision** (V, `app/test/updates_test.dart` and
`app/test/update_screens_test.dart`, `crates/app/tests/device.rs`, and
on the Android 14 emulator 2026-12-23 against the real GitHub: the first
check after setup, Check now, the offline message, What's new in the
browser, Licenses, and the home note and Skip with a made-up 0.3.0. The
running Windows app is hand check 19).
- Once a day, while Syncmax is open and set up, Dart's own HTTP client
  asks GitHub's API for the latest release. An hourly timer looks
  whether a day has passed, so a failed check is tried again. The request
  names only the app (`User-Agent: Syncmax`). It is on by default, and
  Settings, Privacy says what it does.
- A release counts only if it has a file for this device. Releases so
  far carry only an APK, so a PC hears of none until a Windows package
  ships with `windows` in its name.
- A newer version shows as a note on the home screen: get it (its release
  page in the browser) or skip that version. The link is built from the
  version number, never taken from the answer. Installing is G16.
- `app.json` keeps the switch, the time of the last answer, the version
  found and the one skipped. If the file cannot be read, no check runs on
  its own and none is saved: the check might be turned off in there.
  Settings are saved one change at a time, so a check cannot undo a
  choice made in the same moment.
- A failed check shows in Settings only. Being offline is no error.
- What's new opens the release page of the running version. The CHANGELOG
  is written for developers; the release notes are for users.
- Licenses is Flutter's page plus the Rust crates' license files, which
  Flutter does not know of. `scripts/rust_licenses.py` collects them and
  `ci_local.sh` fails if the list is out of date.

**Rejected**: asking from Rust (an HTTP client in the core for one
request); a background job for the check (G5 brings notifications, and
the phone app is opened often enough, A); showing the bundled CHANGELOG.

---

## 2026-12-22 D35. Share to Syncmax on Android

**Criteria** (A). From the gallery or any app, the user can send files
to a synced folder in a few taps. The copy follows D34's rules, with no
second write path. A share the user backs out of leaves nothing behind.

**Decision** (V, `app/test/share_test.dart` 6 tests, screenshots, and
on the Android 14 emulator 2026-12-22: a two-file share from the Files
app through the real share sheet, into a picked folder, with the same
SHA-256 as the originals, and a second share of the same file saved as
`share-test-1 (2).png` beside the untouched first. A real phone's
gallery is hand check 18).
- MainActivity takes `ACTION_SEND` and `ACTION_SEND_MULTIPLE` of any
  type. It keeps the shared URIs while the activity lives (the share's
  read grant lasts that long) and tells Dart when one arrives while
  Syncmax is open (`singleTop`, `onNewIntent`).
- Dart opens Save to Syncmax: the shared names and the folders. A
  folder choice asks MainActivity to open the files, then calls the
  same `add_files` as Add files, into the folder's top. A Receive only
  folder is shown but cannot be chosen.
- Back drops the share. Text shared on its own (no file) is ignored;
  quick send (0.4) takes text.

**Rejected**: a separate share activity (a second Flutter engine, or a
Kotlin screen to keep in step); choosing a subfolder in the share page
(one more step for a rare need; Add files covers it).

---

## 2026-12-22 D34. Add files from the app

The user asked for upload in the app (2026-12-22). D24 kept the files
list read-only. This narrows that: the app can add files, but it is
still not a file manager (no rename, move or delete).

**Criteria** (A). A copy never replaces a file, even one that appears
during the copy. A crash leaves no half-written file under a real name.
The file can reach a Windows PC. Nothing is written to a folder that
would not send it, or that is missing (rule 6). The picked file is only
read.

**Decision** (V, `crates/app/tests/upload.rs` 7 tests and 2 unit tests,
`app/test/files_test.dart`; the real pickers are hand check 17).
- The Files page has Add files (an icon button on a phone). The
  system picker chooses one or more files; they go into the
  directory shown.
- Each copy takes the path a synced file takes: a temp file under
  `.syncmax/tmp`, fsync, then a no-replace move (rule 1), then the
  source's mtime. It runs on the folder's own thread
  (`App::with_engine`), then scans, so the files sync at once.
- A taken name gets a number before the extension: `photo (2).jpg`.
- Characters Windows refuses become `_`; a trailing dot or space goes.
  A name still not storable (`CON.txt`, `.syncmax`) is refused, not
  renamed.
- Receive only and a missing folder refuse, with nothing written.
  Files matching the ignore patterns are added, and the message says
  they stay on this device.
- On Android, MainActivity opens each picked file and hands Rust a
  detached read-only descriptor, which Rust owns and closes.

**Rejected**: Dart copying through the OS (a second write path that
skips rule 1); Kotlin writing through SAF (same, and a copy per
platform); replacing a file of the same name (breaks the core promise).

---

## 2026-12-22 D33. Start with Windows, start in the tray, close to tray or quit

**Criteria** (A). No admin rights and no installer step. Turning it off
leaves nothing behind. A start at sign-in can skip the window, and the
window must know that before Dart runs, or it flashes. Closing the
window keeps syncing by default, as before.

**Decision** (V, `crates/app/src/startup.rs` tests,
`app/test/settings_test.dart`; the real sign-in start is hand check 16).
- Start with Windows is a `Syncmax` value under the user's
  `Software\Microsoft\Windows\CurrentVersion\Run` key: the exe path in
  quotes, plus `--minimised` when Start in the notification area is on.
  The registry is the only record, so the switch shows what Windows
  will do. Written with `windows-registry`, a safe API already in the
  lockfile. The value names the exe that turned it on; a moved app
  turns it off and on again.
- The Windows runner skips its first `Show()` when the command line
  has `--minimised` (`app/windows/runner/flutter_window.cpp`); the tray
  icon's Open shows the window.
- Close to tray is `close_to_tray` in `app.json`, on by default. Off,
  the close button quits as the tray's Quit does.
- The tray menu gains Settings. Erase this device (D32) also removes
  the Run value.
- Tests never touch the real Run key: the Rust test uses its own key,
  and the app's widget and integration tests fake the host.

**Rejected**: a shortcut in the Startup folder (a second file to keep
in step, same effect); a scheduled task (needs more rights and a
delay setting nobody asked for).

---

## 2026-12-22 D32. App settings, part 1: Settings page, device name, theme, reset

**Criteria** (A). One page for the app as a whole; a folder's own
options stay on its card. Nothing here may delete a file in a folder.
The app's own settings live in the device's home, so Erase removes
them with the rest.

**Decision** (V, `crates/app/tests/device.rs`,
`app/test/settings_test.dart`, screenshots `app-settings*`).
- A Settings page opens from a gear in the home app bar. Groups: This
  device, Appearance, Privacy, Reset. Step 1b adds startup and tray,
  step 1c updates and about.
- App settings are `<home>/app.json` (`AppSettings` in
  `crates/app/src/device.rs`). The daemon never reads it. A missing
  file or field takes its default and an unknown field is ignored. A
  broken file is an error on the home screen; the defaults apply until
  a setting is saved.
- Rename this device: one line, 1 to 64 characters
  (`MAX_DEVICE_NAME`). The name travels only at pairing
  (`crates/net/src/pair.rs`), so devices paired earlier keep the old
  one, and the dialog says so.
- Theme: System, Light or Dark. System follows the OS, as before.
- Privacy is a statement with no switch. It holds because the
  transport has no relays, no address lookup and no port mapping
  (`Node::bind` in `crates/net/src/lib.rs`). Step 1c's update check
  will be the first call to a server; the statement will name it.
- Leave all folders removes every folder as D30's remove does. Files
  stay, and joining again sets the old index aside.
- Erase this device stops the daemon and removes a fixed list of home
  entries (`ERASED`): key, config, index, status, cloud, removed and
  app.json. Not the whole home folder: `SYNCMAX_HOME` may point next to
  the user's own files. Each folder's `.syncmax` (marker and history)
  stays in the folder. It is refused while a background sync runs and
  asked twice. The app then shows setup; the new key makes a new
  device. Android's background job already skips a home with no config.

**Rejected**: storing settings on the Dart side (shared_preferences).
The UI keeps no disk state (`app/lib/src/host.dart`), and a second
store would survive Erase. Deleting the whole home folder on Erase:
see above.

**Would change if**: paired devices need the new name. Then a name
update goes over the sync link, with the devices list (G2).

---

## 2026-12-22 D31. History settings: days, a size limit, Empty history

**Found first** (V, grep for callers in `crates/` and `app/rust/`,
2026-12-22). `Engine::prune_history` had no caller, so history grew
without end. ARCHITECTURE promised 30 days "capped by a disk budget the
user can see"; neither the 30 days nor the budget ran.

**Criteria** (A). The default keeps rule 2's promise: 30 days. A user
can keep more or less and cap the space. A change that removes versions
says so first. Pruning never touches a user file, never runs on a
missing folder (rule 6), and never lists a version it cannot restore.
Each device decides for itself, as with D27 to D29.

**Decision** (V, `sim/tests/history.rs`, `crates/app/tests/history.rs`,
`app/test/folder_settings_test.dart`).
- Settings live in the index's settings table, per device
  (`HistorySettings` in `crates/index/src/history.rs`): keep days, 1 or
  more, or forever; and an optional size limit in bytes. Default: 30
  days, no limit, so folders from before D31 keep what they promised.
- The folder thread prunes when it starts and every hour
  (`PRUNE_EVERY` in `crates/daemon/src/folder.rs`), also while paused:
  pruning is local. A settings change prunes at once.
- The size limit removes the oldest versions first, but never one kept
  for less than a day (`MIN_KEEP`), so the latest change can always be
  undone. History can sit over the limit for up to a day.
- Empty history removes every kept version of the folder on this
  device. The app confirms first and says the files stay.
- With the folder or its marker missing, prune does nothing and Empty
  history is refused (rule 6): the versions cannot be seen then.
- A version's index row goes before its file. A crash between the two
  leaves an unlisted file (wasted space, A: no sweep yet), never a
  listed version that cannot be restored. A crash test covers every
  step of Empty history.

**Safe for transfers** (V, `crates/engine/src/fetch.rs`). Fetch and
peer requests read chunks from history files. A pruned file reads as
not found: fetch tries the next place or asks the peer.

**Not done** (A). The size counts each version's full size, as stored
today (whole files). Chunk-level history (ARCHITECTURE rule 2) would
need a new count. Versions left in `<home>/removed/` by D30 are not
counted or pruned.

---

## 2026-12-21 D30. Manage a folder on this device

**Criteria** (A). A label change should keep the same share and path.
Removal must work with the drive unplugged and keep all files. The list
should include offline devices without suggesting a folder is shared
with every device this computer knows.

**Decision** (V, management tests in `crates/app/tests/rules.rs` and
config code in `crates/daemon/src/lib.rs`). Rename changes the local
config label by folder ID. Moving the directory would also require
access to its parent, which a phone may lack. Remove drops the local
folder entry, including its key, and its peer and cloud associations.
It drops peers and stores with no remaining folders. Both operations
restart a running daemon so its workers and routes match the config.
Other folders can reconnect during this restart.

The files and marker stay in place. Removing a folder takes its history
out of the UI. Pair again to join the original share.

**Joining again** (V, `rejoining_a_removed_folder_in_a_new_place_deletes_nothing`
in `crates/app/tests/rules.rs`, 2026-12-22). Remove left the index in the
home, and pairing into the same folder ID reopened it. Into a new, empty
location, its first scan read every listed file as deleted and sent the
deletes on: the test lost the other device's only copy. Pairing now moves
a leftover index, its cloud caches and its status file to
`<home>/removed/<folder>-<time>/` before it creates the folder
(`Home::set_aside`), so a join always starts as a fresh first sync.
Moved, not deleted: the old history stays on disk. Removal itself still
only edits the config, so it works with the drive unplugged. Adding the path as a new folder creates a new ID. Other devices
keep their settings and keys. Removal does not revoke a device.

**Devices** (V, `crates/daemon/src/folder.rs` and `crates/app/src/view.rs`).
The list uses configured peers for this folder. Live links alone would
lose every offline device. Each worker saves the time of a link opening
or an incoming frame by device ID in its existing status file. It loads
those times on restart. Older files have no timestamps. The time is
local to this folder and depends on the device clock. A crash can lose
contact since the last status write.

## 2026-12-20 D29. Network and power rules: the pause gate, fed by the OS

**Question**: folder options step 4, first part (row 3b of
[plans/folder-options.md](plans/folder-options.md)). Which rules does
each platform offer, what are the defaults, how does a folder wait, and
how does Syncmax read the network and power state without `unsafe`
code?

**Criteria**: a rule that stops being met leaves the folder as a crash
or a pause would (must, never-lose-data rules 1 and 2); the folder
resumes on its own (must); the card says why it waits (must); the
Android background job does not wake for nothing (high); no `unsafe`
in the workspace crates and no new heavy dependency (high); cheap to
reverse.

**Rules and platforms.** Three rules per folder, per device, saved in
`config.json` (`FolderConf.rules`), as a pause is (D25):

| Rule | Android | Windows | Waits while |
|---|---|---|---|
| Not on mobile data | Shown | Hidden (shown only if set from the CLI) | The connection is cellular. A hotspot counts as Wi-Fi |
| Not on metered connections | Shown | Shown | The connection is metered: mobile data, a hotspot, a capped Wi-Fi |
| Only while charging | Shown | Shown | No charger or AC power. On a desktop PC it is always met |

On a PC "not on metered connections" is the useful network rule:
Windows marks a phone hotspot or a capped Wi-Fi metered, and few PCs
have a cellular modem. Laptops get "only while charging".

**Defaults.** Off on a PC. On a phone, "Not on mobile data" is on: a
folder with no saved rules gets `Rules::platform_default()`, so a
phone waits for Wi-Fi unless the user turns it off. This follows
ARCHITECTURE ("Wi-Fi only for big transfers") and what photo backup
apps do (A: Google Photos and OneDrive back up on Wi-Fi only by
default; not rechecked today). A size threshold ("small changes may use
mobile data") would need per-file gating in the engine; it is a
follow-up. Folders made on a phone before D29 have no saved rules, so
they wait for Wi-Fi too after the update; their cards say so.

**How a folder waits.** The D25 gate, unchanged in what it does: it is
held when the folder is paused or a rule is unmet, and "Sync now"
opens it once, as for a pause (the user's explicit ask; on a phone that
may use mobile data). Every gate reads one shared `Conditions` (an
atomic), so a change of network reaches every folder's thread, dial
loops, accept loop and cloud threads within one tick, with no fan-out
code. A held gate drops links between engine calls, the network-loss
path, so a half-fetched file stays a temp file and is fetched again
later. V, `crates/app/tests/rules.rs`, 2026-12-20: a 64 MB fetch cut by
"only while charging" left no partial file and arrived whole once
plugged in; a folder waiting for an unmetered network neither sent nor
applied, survived a restart, and caught up on its own on home Wi-Fi.
With the rule check removed from `Gate::held`, both of those tests
fail; the third (the background job skips a waiting folder) checks the
job's folder choice. No engine or simulator rule changed.

Until the OS has answered, a folder with a rule waits ("Checking network
and power"): a phone on mobile data must not sync a Wi-Fi-only folder
in the moment before Android reports. A folder with no rules ignores
the unknown state.

**Reading the state.** Options, for each platform:

| Option | No `unsafe` here | Weight | Metered on Windows | Notes |
|---|---|---|---|---|
| **(a) Windows: WinRT through the `windows` crate (chosen)** | Yes: safe wrappers | None new: 0.62 is already built for iroh's `netwatch` | Yes: `ConnectionCost` | Also `IsWwanConnectionProfile` and `PowerManager::PowerSupplyStatus` |
| (b) Flutter plugins (`connectivity_plus`, `battery_plus`) | Yes | Two plugins | No: neither reports cost on Windows | Would not cover the CLI daemon either |
| (c) Win32 `GetSystemPowerStatus` and Network List Manager | No: raw calls | `windows-sys` | Yes | Needs `unsafe` in the daemon |
| **(d) Android: Kotlin platform APIs over JNI (chosen)** | Yes (Kotlin) | None | n/a | `ConnectivityManager` default-network callback, `NET_CAPABILITY_NOT_METERED`, `TRANSPORT_CELLULAR`, the sticky battery intent's `EXTRA_PLUGGED` |

The Windows app and the CLI's `syncmax run` read the state every 5 s on
a thread (`rules::follow_system`). V: `rules::tests::windows_answers`
calls the WinRT APIs on the dev machine with no COM setup by the
caller. A: a 5 s poll costs at most a few seconds of metered traffic
after a switch; WinRT change events would close that gap. On Android,
`Conditions.kt` pushes the state into Rust (`Native.setConditions`) on
every change of the default network or the charger, from the activity
and from each background job, so a rule that breaks mid-job makes the
folder wait at once. Kotlin reaches the same `App` as Dart, since the
bridge keeps one per home and process.

V, Android 14 emulator (`syncmax_spike_api34`, `app/e2e/rules.sh`),
2026-12-21: with a folder that has every rule on, `adb emu power ac
off` made it wait for charging and `ac on` ended the wait; `svc wifi
disable` (the emulator falls back to its cellular network) made it wait
for Wi-Fi and `enable` ended it. Logcat shows Kotlin reporting each
change. U: a metered Wi-Fi was not simulated on the emulator; the Rust
tests cover that rule.

**Background job.** The WorkManager constraints follow the rules every
live, shared folder has (`App::background_rules`): all need "not
metered" gives `UNMETERED`; all need "not on mobile data" gives a
network request for Wi-Fi or Ethernet (Android 9 and later; before
that `UNMETERED`, which is stricter); all need charging gives
`setRequiresCharging`. The periodic job is re-enqueued with `UPDATE`
when rules or pauses change. Expedited jobs (Sync now from the app
bar, and the sync when the app leaves the screen) take only network
constraints, so their charging rule is left to the gates. V, emulator,
2026-12-21: `dumpsys jobscheduler` showed the periodic job with
`charging=true` and a Wi-Fi or Ethernet network request, and the
expedited job with the same request and no charging constraint. The gates
decide in every case; the constraints only save wake-ups.

**CLI.** `syncmax folder rules [RULE on|off]...` with the daemon
stopped, RULE one of `no-mobile-data`, `no-metered`, `only-charging`.

**Would change if**: testers want small files on mobile data (a size
threshold, the plan's "big transfers"), the 5 s poll shows up as
metered traffic (switch to WinRT events), or the app settings' global
defaults for new folders (G6 and G7, 0.4) replace the platform default.

---

## 2026-12-20 D28. Ignore patterns belong to one device and never delete

**Question**: folder options step 3 (row 3a of
[plans/folder-options.md](plans/folder-options.md)). Which pattern
syntax, where do the patterns live, and what does the engine do with a
path that is, was, or becomes ignored, without breaking the
never-lose-data rules?

**Criteria**: a syntax people already know (must); nothing is deleted
on any device because of an ignore (must, rules 2 and 3); a path that
stops being ignored meets the normal conflict rules (must, rule 4);
works with one-way folders (D27) and the cloud peer (must); cheap to
reverse.

**Syntax.** Gitignore patterns, matched by the `ignore` crate
(ripgrep's matcher). V, `crates/engine/src/ignore.rs` tests. `*.tmp`
matches anywhere, `/build` at the top only, `logs/` directories only,
`!keep.tmp` takes a file back, and nothing inside an ignored directory
can be taken back. A later pattern wins, as in git. Syncthing's
`.stignore` uses a similar syntax, but its first match wins (V, its
docs at docs.syncthing.net/users/ignoring.html, read 2026-12-20).
Matching ignores case, because one folder syncs between Windows and
phones. A small custom matcher was the alternative; the crate gives
exact gitignore behavior for about the same cost. Reversible: the
matcher sits behind `Ignores`.

**Where patterns live.** Per device, in the folder's index, like
direction (D27). Options:

| Option | For | Against |
|---|---|---|
| A synced file in the folder | Every device agrees with no effort | A change on one device hides or exposes files on all; a rule file and the files it rules arrive in either order, a new engine race |
| Per device (chosen) | A phone can skip what a PC keeps; no new race; same model as D27 | Set on each device |
| Both (a synced include) | Shares a base list | Has both costs; later if people ask |

False: "Syncthing's `.stignore` syncs to every device". Its docs say the
file is never synced; a synced file can be pulled in with `#include`.

**Defaults.** A "Skip system files" switch, on for new folders and for
folders made before D28: `.DS_Store`, `._*`, `.Spotlight-V100/`,
`.Trashes/`, `.fseventsd/`, `Thumbs.db`, `ehthumbs.db`, `desktop.ini`,
`$RECYCLE.BIN/`, `System Volume Information/`, `~$*` and `.~lock.*#`
(Office and LibreOffice lock files). A junk file already synced simply
stops syncing; nothing is deleted.

**Engine rules (V, `sim/tests/ignores.rs`, written first; 11 of 12
failed before the engine change).**

- An ignored path is not walked (a PC skips an ignored directory
  without listing it), not sent and not applied. Its index row stays as
  it was, so a file that becomes ignored is neither deleted here nor on
  other devices.
- Remote versions of an ignored path are kept as needs, held apart from
  direction's holds (`held = 2`). They are not fetched, applied or
  counted by the mass-change guard, nor shown as skipped by a direction.
- When a path stops being ignored, the next scan records the local file
  as a change, and any waiting remote version meets it under the normal
  rules: an edit made while ignored and a newer remote edit both stay
  (rule 4); a delete made while ignored loses to a remote edit (rule 3).
  `set_ignores` commits the settings, the holds and the release below
  in one transaction and asks for a scan; the app and CLI run it at
  once. Until then the executor's disk check holds back a version that
  would replace an unseen local change.
- What the user does to an ignored file is not a sync event until the
  path stops being ignored: a delete made meanwhile then goes out (and
  loses to any remote edit, rule 3). Renaming a synced file to an
  ignored name sends a delete of the old name, as in git; the other
  devices keep that version in history (rule 2).
- A directory deleted elsewhere keeps its ignored files and so stays
  here. There is no Syncthing `(?d)` option: deleting ignored files is
  never worth the risk (V, `crates/app/tests/ignores.rs`, real files).
- Direction: Make the others match skips ignored paths, so it never
  deletes them elsewhere. Undo skips them. A receive-only change to a
  path ignored before it was released stays private, and goes out when
  the path stops being ignored. Restore and resolve refuse an ignored
  path.
- A conflict copy is ignored exactly when the file it copies is. With
  `*.txt` and `!a.txt`, the copy `a (conflict, ...).txt` would match
  `*.txt`; rule 4 must still get its copy (seen by the simulator audit
  before the fix).
- The cloud peer needs no change: ignored paths never reach the log,
  and remote ones wait as needs (V, `sim/tests/cloud.rs`).

The simulator's file system now records any engine call that moves,
replaces or re-times an ignored path as an I2 violation, and
`--ignore-ops` mixes pattern changes into random runs. All devices stop
ignoring before the final convergence check. V, 2026-12-20, all from
seed 0: 1,000 seeds with `--ignore-ops`, 1,000 adding `--direction-ops
--app-ops`, 200 each with `--cloud mixed --gc 1` and `--cloud alone
--gc 2`, 0 failed.

U: Android's SAF walk lists an ignored directory before skipping it
(the default `walk_except`); slow only for huge ignored trees.

---

## 2026-12-20 D27. Sync direction belongs to one device

A phone can send photos to a PC and then free space. The PC chooses
Receive only and turns on Keep files deleted elsewhere. The phone can
choose Send only. Other folders keep their own settings.

**Decision (V, engine and simulator tests).** Store direction in the
folder index. Existing indexes default to Two-way. The setting and any
edits released by a switch commit in one transaction. A pause remains
independent of direction.

- Send only keeps the latest incoming version per path in the needs
  table. These paths count as skipped and do not block idle. "Make the
  others match this device" records a version above both known versions
  for each skipped path. A missing local file means a deletion. The
  receiving device keeps replaced files in history. Later edits can
  still conflict.
- Receive only keeps local changes private. The index saves the last
  shared version and its chunk list on the first local change. Private
  edits keep that version vector. Bumping it on every edit would make
  an unsent change compete with the group's next version. The engine
  skips private rows when it announces changes to devices and cloud
  peers. Shared versions can still pass through.
- A newer shared version replaces a private edit through the normal
  verified write and history path. "Undo my changes here" moves local
  additions to history and requests the saved version for edited or
  deleted files. The current file stays in place until the replacement
  is available. A pending deletion of a locally edited file also moves
  that edit to history on explicit Undo.
- Keep files deleted elsewhere holds remote deletions of live files.
  A later version or a change of direction reopens that decision.
  Concurrent shared versions wait for a resolution from another device
  or a return to Two-way.
- Leaving Receive only records each remaining local change as a new
  shared version. The app asks first. Skipped changes go through the
  ordinary conflict and mass-change checks when the mode permits them.

V, 2026-12-20. The direction tests in `sim/tests/rules.rs` and
`sim/tests/cloud.rs` cover recovery, reconnects and changes in flight.
Run `cargo run --release -p syncmax-sim -- --direction-ops --app-ops`
to mix changes of direction with edits, faults and app actions. The
final check returns all devices to Two-way.

V, `crates/engine/src/direction.rs`. Undo needs a source for the old
bytes. The saved chunk list alone cannot recreate them. U whether a
peer still has every chunk when the folder comes back online.

---

## 2026-12-19 D26: Default folder: Documents/Syncmax, found in Rust; OneDrive and Dropbox found by their paths

**Question**: the user asked (2026-12-19) for all of Syncmax to live under
`Documents/Syncmax` on the PC and the phone (design:
[plans/app-settings.md](plans/app-settings.md), "Default folder"). How does
the PC find Documents, how does it tell that another sync tool already
syncs Documents, and how does a folder received in pairing get its name
before the user knows it?

**Criteria**: the Documents known folder, never a hardcoded
`%USERPROFILE%\Documents` (must); never put Syncmax's folders inside
another sync tool's folder (must); a received folder never mixes with
files already there (must); one function that later work (quick send's
`Received`, 0.4) reuses (high); no `unsafe` code (the workspace denies
it) (high); no new UI step for the user (medium).

Finding Documents:

| Option | Known folder | No `unsafe` | Reusable from Rust |
|---|---|---|---|
| (a) Dart `path_provider` | Yes | Yes | No |
| (b) Our own `SHGetKnownFolderPath` call | Yes | No: needs an `allow(unsafe_code)` | Yes |
| **(c) The `dirs` crate (`document_dir`)** | Yes: `FOLDERID_Documents` | Yes | Yes |

Telling that Documents is synced:

| Option | Catches | Misses |
|---|---|---|
| (a) OneDrive's registry keys (`HKCU\Software\Microsoft\OneDrive\Accounts\*\UserFolder`) | Every OneDrive account | Dropbox; needs registry code |
| **(b) The env vars OneDrive sets, OneDrive's folder names, Dropbox's `info.json`** | OneDrive personal and the first business account (env), any "OneDrive - Org" folder (name), Dropbox Backup | A tool that syncs Documents in place (below) |
| (c) Ask the user | Everything | Adds a question every user must answer |

**Decision**: (c) for Documents, (b) for the check.

1. `syncmax_daemon::places::default_parent()` is the one answer to "where
   do Syncmax's folders go on this PC": `dirs::document_dir()`, which
   calls `SHGetKnownFolderPath(FOLDERID_Documents)` on Windows (V: read
   in `dirs-sys` 0.5.0, `src/lib.rs`), joined with `Syncmax`. The app
   reads it through the bridge (`default_parent`), and the Dart `Host`
   passes it on as `defaultParent()`. Quick send (0.4) puts received
   files in its `Received` folder.
2. Documents counts as synced when it is inside one of: `%OneDrive%`,
   `%OneDriveConsumer%`, `%OneDriveCommercial%`; a folder named
   `OneDrive` or `OneDrive - <org>`; a Dropbox folder named in
   `%APPDATA%` or `%LOCALAPPDATA%` `\Dropbox\info.json`. Then new
   folders go in `<home>\Syncmax` (`FOLDERID_Profile`), and the add-folder
   sheet and the join page say why in one line ("Documents is in
   OneDrive, so new folders go in C:\Users\me\Syncmax: two sync tools on
   the same files fight over them"). Paths compare without case, as
   Windows does. V: unit tests in `crates/daemon/src/places.rs` for each
   rule. A: OneDrive sets these env vars for a signed-in user (seen on
   this PC: `OneDrive` and `OneDriveConsumer`, Documents not moved);
   OneDrive Known Folder Move itself not tried here. U: Google Drive's
   "Back up folders from your computer" and other tools that sync
   Documents where it is; they are not detected. A Documents redirected
   to a network share is used as it is.
3. Adding a folder on a PC opens a sheet: a name, the path it will have
   (`<parent>\<name>`, made if missing; an existing folder is used as it
   is, since the path is shown first), and "Choose another folder" for
   the picker as before. A name that cannot be a folder on Windows is
   refused with the reason (`places::check_name`, the same rules as
   synced paths).
4. A folder received in pairing on a PC goes under the default parent,
   named after it, through a new offer, `Offer::TakeInto(parent)`: the
   name arrives only in the pairing grant, after the user has acted.
   Since the user never saw that path, an existing folder with files is
   skipped for `<name> (2)` and so on; a name that cannot be a folder
   becomes `Shared folder`. The join page says where it goes and offers
   "Choose another folder". V: `crates/app/tests/default_folder.rs`
   pairs two apps and checks the `(2)` folder and the untouched file.
5. The phone: Android lets the app reach shared storage only through
   the picker (SAF), so the picker opens at `Documents/Syncmax`
   (`EXTRA_INITIAL_URI`), after the app makes that folder with a plain
   `mkdirs` on Android 11 and later. V: on the Android 14 emulator
   (`syncmax_spike_api34`, 2026-12-19), a fresh install whose manifest
   asks only for `INTERNET` made `/sdcard/Documents/Syncmax` on Add
   folder, and the picker opened inside it (breadcrumb "Documents >
   Syncmax", "Use this folder"). The user makes or picks the folder
   inside with the picker's "new folder" button. Android 10 does not
   allow `mkdirs` there (A: scoped storage without the legacy flag; not
   tried), so its picker opens at Documents. Takes on the phone use the
   same picker.
6. Never lose data: no engine change. The new code chooses where a new
   folder goes and refuses to mix a received folder with existing files;
   it never writes into an existing folder's files.

**Would change if**: testers have Documents synced by a tool the check
misses (then read OneDrive's registry keys, or ask once), or G8 (0.4)
lets the user pick the parent, which then replaces `default_parent` as
the stored setting.

---

## 2026-12-19 D25: Pausing a folder: a gate per folder in the daemon, the setting in the config

**Question**: step 1 of [plans/folder-options.md](plans/folder-options.md)
gives each folder an auto sync setting, Live or Paused, with "Sync now"
on a paused folder and Pause all in the tray and the app bar. Where does
the switch live, and how does it reach a running daemon?

**Criteria**: a pause never loses data: it leaves the folder as a crash
or a lost link would (must); nothing goes in or out of a paused folder,
cloud included (must); the setting survives a restart (must); it takes
effect without restarting the daemon, so other folders keep their links
(high); "Sync now" can run a paused folder once (high); the folder's
history, conflicts and files stay open while paused (medium); no engine
change, so no new simulator rules (medium).

| Option | Like a crash | Nothing in or out | No restart | Sync now | Calls while paused | No engine change |
|---|---|---|---|---|---|---|
| (a) Restart the daemon without the paused folder | Yes | Yes | No: every link drops | Another restart | No: "folder is not running" | Yes |
| (b) A paused mode in the engine | Needs new rules and tests | Links stay up, idle | Yes | Yes | Yes | No |
| (c) Stop only the folder's thread | Yes | Yes | Yes | Restart the thread | No | Yes |
| **(d) A gate per folder that the folder thread, its links and its cloud threads read** | Yes: the link-loss path | Yes | Yes | Yes: open it once | Yes | Yes |

**Decision**: (d).

1. `FolderConf.paused` in `config.json` (absent means live, so older
   configs load). The app sets it with `set_paused` and
   `set_all_paused`; the CLI with `folder pause` and `folder resume`
   while the daemon is stopped.
2. While the daemon runs, each folder has a `Gate` (paused, plus a count
   of "sync now" runs), published to the app as `FolderGates`, as
   `FolderCalls` is. The app saves the config and flips the gate under
   the daemon lock, so a daemon that starts meanwhile reads the saved
   value.
3. A held gate: the folder thread drops every link with the reason
   "paused" (the network-loss path, `Engine::disconnected`), refuses new
   ones, and neither scans nor polls. Dial loops wait; the accept loop
   closes the folder's links; cloud threads disconnect and make no store
   call. App calls (history, restore, conflicts, files) still run. A
   resume scans at once for what changed meanwhile.
4. Never lose data: no engine code changed. The gate is read between
   engine calls, so no apply is cut short; a half-fetched file stays a
   temp file (rule 1) and is fetched again on resume. V: a pause during
   a 64 MB fetch left no partial file at the path, and the file arrived
   whole after resume (`a_pause_in_the_middle_of_a_transfer_leaves_no_partial_file`,
   `crates/app/tests/pause.rs`, 2026-12-19).
5. "Sync now" (`sync_folder_now`) opens the gate until the folder
   settles, as the phone's background job decides it (idle, linked,
   caught up, for 1.5 s), or 30 minutes pass, or no device answers in
   20 s; then the folder is paused again. Settling now also needs 1.5 s
   with no frame from any peer: a peer that still fetches from this
   device sends chunk requests, so its quiet means it has what it asked
   for. This applies to `sync_once` too (A: the protocol has no
   keepalive frame, so a quiet link means no work; V: no such frame in
   `crates/engine/src/wire.rs`).
6. The phone's background job, and its app-bar Sync now, leave paused
   folders alone ("nothing to sync: every shared folder is paused").
7. The folder card says "Paused" with Resume; the settings sheet has
   Live or Paused and, when paused, Sync now. "Paused" now means only
   the user's pause: the mass-change guard's state, which read "Paused:
   N changes wait for approval", reads "Waiting for approval: N
   changes".
8. The other device shows "Waiting for <this device>", since the close
   reason does not reach its UI yet. Its dial loop retries every 2 s,
   the same as when this device is off (A: the battery cost on a phone
   is not measured).
9. `syncmax-app` reads, changes and saves the config under one lock for
   pairing, adding a folder and pausing, so a pause from the tray during
   a pairing cannot undo either change.

**Would change if**: testers want the other device to say "paused on
DESK-PC" (then send the reason, or keep an idle link open), or the 2 s
redials show up in a phone's battery use.

---

## 2026-12-19 D24: A files list in the app; Explorer and the Android picker stay the file browser

**Question**: the user asked whether the app should have a place to see,
upload and download a folder's content. The plan leaves browsing to
Explorer and the Android Files app, puts sending in M5 and download on
demand in M6, and lists a web file browser as a non-goal. What, if
anything, does the app show of a folder's files before then?

**Criteria**: the UI never touches disk or network itself, except to
hand a path to the OS (must); it shows what the engine knows, which a
file manager cannot: which device made a version, what is on its way
(high); it stays fast at the plan's million files per folder (high); M6
can add "download" to files that are not on this device (medium); it
keeps 1.0's scope (high).

| Option | UI off disk | Engine's view | 1M files | Room for M6 | Scope |
|---|---|---|---|---|---|
| (a) Nothing: Explorer and the Files app only | Yes | No | n/a | No place for it | Same |
| **(b) A files list from the index, plus "Open folder" and "Show in folder"** | Yes | Yes | Yes, paged (V, below) | Yes: `local` per file | Small |
| (c) A full file manager: upload, rename, move, delete | Yes, through Rust | Yes | Yes | Yes | Large: a second Explorer, and more ways to lose data |
| (d) The list from a disk walk in Dart | No | No: misses incoming and held changes | Slow on big folders | No | Small |

**Decision**: (b), the middle path the user agreed to on 2026-12-19.

1. Each folder card gets **Files** and **Open folder**. Files lists one
   directory at a time, subfolders first, from a new `syncmax-app` call,
   `list_files(folder, dir, cursor, limit)`, over two index queries
   (`Index::list_dirs`, `Index::list_files`). A subfolder opens as its
   own page, so Back goes up a level.
2. A file shows its size, when it changed and on which device ("on this
   device" for its own), and a line when a different version from a peer
   waits to be applied ("A newer version from Pixel 8 is on its way").
   That is all the index knows about other devices: it does not record
   which peers hold a copy now (V: `files` and `needs` tables,
   `crates/index/src/schema.rs`).
3. Tapping a file opens it in its default app. Its menu has "Show in
   Explorer" (`explorer.exe /select, <path>`, A: the form Microsoft's
   Explorer switches article gives; checked by hand in PENDING item 7)
   and "History", which opens D23's history page for that file
   only. On Android, "Show in Files app" opens the folder that holds the
   file: SAF has no way to select a file in the Files app (A: no such
   intent in `DocumentsContract`; not checked on a device). Opening a
   folder sends `ACTION_VIEW` with the directory MIME type, which the
   system Files app answers (A: not checked on a device yet).
4. Pages hold 200 items. A page never reads a subfolder's contents: it
   seeks past `dir/sub/` to `dir/sub0` in the path index ("/" sorts right
   before "0"). V: with a million files under one subfolder plus 20,000
   in another, a page of the folder's top took 0.3 ms, 200 subfolder
   names 1.0 ms, and a page in the middle of the 20,000 took 1.2 ms
   (`a_page_of_a_million_file_folder_is_fast` in
   `crates/index/tests/list.rs`, release build, in-memory index,
   2026-12-19). A test pins every listing query to the path index.
5. (Replaced by D39.) Order is the index's byte order: `B.txt` lists before `a.txt`, and
   `docs-old` before `docs`. A case-blind order would need a second
   index or a sort per page (A: not needed for a preview; PENDING).
6. Reading only. No upload, rename or delete; sending stays in M5 and
   download on demand in M6, which adds an action to files whose `local`
   is false. A file that arrives new from a peer shows once it is
   applied: needs for paths the index has no entry for are not listed.

**Would change if**: testers try to manage files in the app instead of
Explorer (then reconsider (c) after 1.0), or M6's placeholders make
Explorer show cloud files well enough that the list adds nothing.

---

## 2026-12-19 D23: History and conflicts in the app: calls on the folder thread, restore replaces

**Question**: Preview 1 needs a history view and a conflicts view in the
app (plan, "Releases and features"). How does the app reach a folder's
engine while the daemon runs in it (D17), and what do restore and
"keep this" do on disk?

**Criteria**: the never-lose-data rules hold, with simulator tests first
(must); a read does not drop the folder's links (high); restore does
what people expect from other sync apps (high); no change to the index
schema or the wire format (medium).

| Option | Rules | Links kept | Expected restore | Schema |
|---|---|---|---|---|
| (a) Stop the daemon per call, as the CLI does | Yes | No: every call drops and redials every peer | n/a | None |
| (b) Open a second engine beside the running one | No: two engines write one folder and one index | Yes | n/a | None |
| **(c) A closure event on the folder's own thread (`Ev::Call`)** | Yes: one engine, calls run between polls | Yes | n/a | None |
| Restore next to the file (`x 2.txt`, the CLI's way) | Yes | n/a | No: the user then renames by hand | None |
| **Restore over the file, which goes to history first** | Yes (rule 2) | n/a | Yes, as Dropbox and OneDrive do (A: their help pages, not re-checked) | None |
| A conflict table in the index | Yes | n/a | n/a | New table and migration |
| **Conflicts found by name** (`decide::conflict_name` parsed back) | Yes | n/a | n/a | None |

**Decision**: (c), restore over the file, and conflicts by name.

1. `syncmax-daemon` publishes each folder thread's sender in
   `FolderCalls`; `syncmax-app` sends `Ev::Call` there while the daemon
   runs, and opens the engine itself with the daemon slot held when it
   does not.
2. Resolving moves files with `rename_noreplace` only: "keep the file at
   the path" sends the copy to history; "keep the copy" sends the file at
   the path to history and moves the copy in; "keep both" renames the copy
   to the first free `x 2.ext`. Restore sends a live file at the path to
   history, then moves the kept version in.
3. The engine records each result in one index transaction instead of
   waiting for the next scan: the scanner compares size and mtime, and a
   copy moved over a file of the same size and mtime would go unseen.
4. A call is refused, with a sentence for the user, when the folder is
   stopped, a file at either path is being fetched, or the disk changed
   since the last scan (`Error::Refused`).

V: simulator tests in `sim/tests/rules.rs` (restore over a file and over
a deleted path, each resolution, refusal), written before the engine
code and failing until it existed; random seeds with the new actions
mixed in (`--app-ops`, a settle halfway so there is history to act on).
A user file whose name matches the copy pattern shows up as a conflict
(A: rare; it resolves like any).

**Would change if**: a control channel to a running daemon arrives for
the CLI (PENDING, CLI follow-ups); then the CLI and the app could share
it. Or conflicts need state a name cannot carry (a three-way merge base),
which would justify a table.

---

## 2026-12-17 D22: App releases move into the source repo; syncmax-releases is deleted

**Question**: the source repo went public on 2026-12-17 (the user's call;
MIT license, commit b65dfad). App builds lived in a separate public repo,
`syncmax-releases`, only because the source was private. Where do builds
go now?

**Criteria**: Obtainium and phones fetch without a token (must); old
links keep working (must); one place to publish and look (high); release
notes can link the changelog and source (medium).

| Option | No token | Old links | One place | Notes can link source |
|---|---|---|---|---|
| **(a) Releases in `syncmax`; archive `syncmax-releases`** | Yes (V, below) | Yes: archived repos keep serving releases (A: GitHub docs) | Yes | Yes |
| (b) Keep publishing to `syncmax-releases` | Yes | Yes | No: two repos per release | Yes, by cross-link |
| (c) Delete `syncmax-releases` | Yes | No | Yes | Yes |

**Decision**: (a). V: syncmax's v0.2.0 release is public, a normal
release marked latest, and its APK downloaded without a login at
50,593,844 bytes with SHA-256 `0fc9acc4...05aa`, the same as the asset in
`syncmax-releases` (curl with no token, and the API's asset digests,
2026-12-17). Release notes now carry the CHANGELOG entry and a source
link. Steps: HANDBOOK, Release.

**Update, same day**: `syncmax-releases` was archived once the user's
Obtainium updated from syncmax, then deleted at the user's request: they
chose (c) over (a) for the old repo. Its old links fail (V: HTTP 404,
2026-12-17); nothing is lost, since syncmax's Releases hold the same
APKs.

**Would change if**: the source goes private again; then builds go back
to a separate public repo.

---

## 2026-12-16 D21: Syncmax takes the family look: Readmax's monochrome

**Question**: Syncmax, Readmax and NoteMax should look like one family.
The two older apps differ (accent, dark grays, corner radii, icon grid).
Which look does the family share?

**Criteria**: the user already approved it (high); suits a phone as well
as a PC (high); matches the shared black-tile app icons (medium).

| Option | Approved | Phone | Icons |
|---|---|---|---|
| **(a) Readmax 0.4.7: monochrome, large radii, 24-unit line icons** | Yes, from a mockup (V, Readmax DECISIONS.md "monochrome look with sheets") | Built for it | Black tile, white letter |
| (b) NoteMax: blue accent, 6 px radii, 16-unit icons | Not asked as a look | Dense desktop editor | Same tiles, but blue chrome |
| (c) A new third look | No | Open | Open |

**Decision**: (a). Values, sources and the Flutter mapping are in
[DESIGN.md](DESIGN.md), written so a later sibling can build to it.
Light or dark follows the system; there is no in-app switch yet.
The S mark stays out of the app's screens: it is the app icon only
(the user's call, 2026-12-17). The app bar shows the name in text.

**Would change if**: the user picks NoteMax's accent for the family, or
NoteMax moves to its own look.

---

## 2026-12-16 D20: The cloud peer is a virtual peer over a five-call store

**Question** (M3 plan, choices 1 to 5 and 7): how does storage the user
already has join a folder's sync group, so that devices never online
together still converge, while the storage sees no name or content?

**Criteria (weight)**: needs only list, get, put and delete from the
storage (must; D12); the engine and its never-lose-data rules stay as
they are (must); the storage learns no file name, content or folder
structure (must); one reader can fetch one chunk without the rest of its
pack (high); the app's mobile builds do not grow until they use it
(medium).

| Option | Engine change | Store needs | Cost |
|---|---|---|---|
| (a) The engine syncs with the store directly: a second exchange path beside peers | Large: every rule gets a second path to check | list, get, put, delete | Two code paths the simulator must cover |
| (b) A "cloud device" process that runs on a server and syncs like a device | None | A server the user runs | Breaks "storage you already have" |
| **(c) A virtual peer: per folder and store, a `CloudPeer` that speaks the engine's frames and keeps its state in the store** | None (one progress batch, below) | list, get, put, delete | The peer reimplements the frame protocol's peer side |

**Decided**: (c), in a new crate `syncmax-store`.

1. **Store trait**: list a prefix, get, get a range, put, delete. No
   conditional write (D12, D18). `MemStore` injects lost writes, stale
   lists, errors and crashes for the simulator; `OpenDalStore` covers
   local disk, WebDAV, S3, Google Drive and OneDrive (OpenDAL 0.60).
2. **Virtual peer**: its engine-side id is BLAKE3 of the folder id and
   the store's name, so two stores of one folder are two peers. It
   serves other devices' logged entries as index batches and chunks from
   packs; what its engine announces, it uploads. A SQLite cache per
   folder and store holds what was read, so a restart reads only new
   segments; losing the cache loses nothing.
3. **Layout**: each device writes only objects named with its own id:
   `logs/<device>/<n>.seg` and `.snap`, `packs/<xx>/<random id>.pack`,
   `gc/<device>.cond`, `leases/<device>.lease`, under
   `syncmax/v1/folders/<folder-id>/`.
4. **Crypto** (D7): a data key derived from the folder key. Each chunk is
   sealed on its own (XChaCha20-Poly1305, its id as associated data), so a
   range read gets one chunk. Segments are sealed, then signed with the
   device key, with the object's path bound in; each names the hash of
   the one before, so a dropped, swapped or replayed segment stops the
   chain, and GC waits until every chain is whole (D18 G1).
5. **Packs of about 8 MiB** with random ids; a pack is read back before
   the segment naming it is written (D18 W2).
6. **Log compaction**: a snapshot every 64 segments (D18 C1).
7. **Daemon**: one plain thread per folder and store owns the peer and
   talks to the folder thread like a network link; OpenDAL's runtime lives
   on that thread, never on the daemon's. Config `clouds` lists stores;
   an option value `$VAR` is read from the environment at start. OpenDAL
   sits behind the daemon's `cloud` feature, which only the CLI turns on.
8. **One engine change**: when every version since a peer's mark came
   from that peer, the engine still sends an empty batch with its
   progress, so the cloud peer's committed point moves (M3 step 8).

**Verified** (V, 2026-12-16): 7,000 simulator seeds with every store
fault and GC on (CHANGELOG); two homes never online together converge
through a disk folder, `rclone serve webdav` and `rclone serve s3`, and
no stored byte shows a file name or its content
(`crates/cli/tests/cloud.rs`). The real-provider test
(`scripts/cloud_real.sh`) passed against the same rclone servers named
as targets in the environment, and deleted its run folder (on WebDAV the
empty folders stay). Real providers: waiting on test logins (PENDING).

**What the storage still sees**: object sizes and times, how many
devices write (device ids are in the paths, A: they are public keys,
not names), the folder id, and how much each device changes over time.
See SECURITY.md.

**Would change if**: a real provider's list staleness or rate limits
break the bounds D18 rests on, or a provider cannot serve range reads
(then whole packs are read, slower but correct).

---

## 2026-12-16 D19: First sync: place new files in batches, small files first

**Problem**: bench scenario 1 took 14.18 s on 2026-12-14 against a 10.4 s
target. The M2 plan's risk table blamed per-file fsync (A). Stage timers
on the receiving device showed otherwise (V, full numbers in
[../lab/results/2026-12-16-first-sync-profile.md](../lab/results/2026-12-16-first-sync-profile.md)):
of 9.3 s busy, fsync was 0.9 s. The costs were a check repeated about 31
times per file (2.5 s), per-file system calls one file at a time (about
2.7 ms a file on Windows), and small files waiting behind a big file's
chunks (about 1.4 s idle).

**Criteria**, written before the options: (1) no never-lose-data rule is
weakened, each file still goes temp, fsync, verify, move without
replacing; (2) the simulator stays deterministic and keeps seeing the same
kinds of calls; (3) the fix follows the measurement, not the plan's guess;
(4) small and local to the receive path.

**Options for the per-file calls**:

| Option | Rule 1 kept | Simulator | Gain (A, from the standalone test) |
|---|---|---|---|
| Group fsyncs into one | Windows has no fsync for several files | same | fsync was only 0.9 s |
| Skip fsync for small files | no | same | about 0.9 s |
| Threads inside the engine | yes | loses determinism | 2.6 to 3.8 times on the calls |
| A batch method on `Fs`, serial by default | yes | same calls, in turn | same as threads, on `StdFs` only |

**Decided**:

1. The case-twin query (rule 7) uses a `COLLATE NOCASE` index, and the
   executor does not decide queued needs again while every job slot is
   taken. A unit test checks the query plan uses the index.
2. `Fs::place_temps`: the executor places new files (nothing live at the
   path, no conflict copy) in one call, each by rule 1: fsync, read back
   through the engine's check, move without replacing, set the mtime.
   The default does them in turn; `StdFs` runs 4 threads. All placed
   files go in one index commit. Replacements and conflicts keep the
   one-file path, where the old file goes to history first.
3. A file whose missing chunks fit in one request is asked for first.
4. 256 files assembled at once instead of 64.

**Why 2 keeps the promise**: each file's own order is unchanged, and the
move still never replaces. A crash after some files of a batch are moved
but before the commit leaves files the index does not know. That state
existed before for one file (a crash between the move and its commit);
the next scan records it as a local file with the same content. The
simulator test `crash_at_any_point_of_a_first_sync_batch_recovers` crashes
the receiver at each of 159 calls of an 8-file first sync and checks the
invariants, equal trees and no conflict copies (V). The Fs conformance
suite gains a `place_temps` check (placed files whole with their mtime, a
taken place not replaced, bytes that fail the check never placed) that
runs on `StdFs`, `MemFs` and the SAF fake (V).

**Why 4 threads**: 4 threads placed 2,000 small files 2.6 to 3.8 times
faster than 1, and 8 were no faster than 4 (V, standalone test,
2026-12-16). In the daemon the overlap is about 2.5 times (V, probe).

**Why 3 and 4**: after batching, b still waited about 1.2 s. Each round of
64 small files queued behind up to 16 MiB (`MAX_OUT`) of big-file answers.
Small files first alone: 8.5 s; with 256 jobs: 6.6 s (one run each).
A big file can be held back while small files fill the budget, but most
small files are one chunk, so it still gets most of it. 256 open temp
files is within Windows and Android limits (A: Android's per-process file
limit not checked on a device).

**Result**: scenario 1 at 7.26, 5.68 and 5.91 s (median 5.91 s) in three
runs on 2026-12-16; v0.2.0 gave 10.08 s in the same sitting (V,
`lab/results/2026-12-16-syncmax*.md`). Simulator seeds 0 to 1999: 0
failed (V). The other five scenarios still meet their targets.

**What is left** (PENDING): temp files are still created one at a time
(1.0 s of b's 4.1 s busy), and single runs vary by up to 2.6 s on this
machine.

---

## 2026-12-16 D18: Cloud GC is safe without a lock; the lease only saves work

**Question** (PENDING, from D12): the cloud peer's GC needs a lease, the
one object several devices write, and rclone's WebDAV server ignores
create-only writes (V, D12). How does GC stay safe on such storage?

**Criteria (weight)**: never deletes a chunk that a committed log entry
references, on any storage that offers only list, get, put and delete
(must); safety does not rest on device clocks agreeing beyond a stated
bound (must); two devices running GC at once waste little (medium);
the simulator can check it with every fault it injects (must).

| Option | Safe on dumb storage | Needs | Cost |
|---|---|---|---|
| (a) One `gc.lease` written create-only, GC only where a probe shows the server refuses a second create (D12) | Only where the probe passes; not on rclone's WebDAV (V, D12) | A conditional write the server enforces | No GC at all on some targets: space grows forever there |
| (b) Per-device lease files, write, wait, list again, the earliest wins (restic's lock files (A)) | Only if lists are fresh within the wait and the earliest-wins rule holds; a stale list or a long pause lets two hold it | Bounded list staleness and pauses | Exclusion is a guess; any slip is data loss |
| **(c) GC rules that are safe for any number of runners, plus (b) as an advisory lease** | Yes, under the bounds below; exclusion is not needed for safety | Bounded list staleness S, commit window W, grace G > W + 2S | Two runners at once may both condemn and then both withdraw: wasted work, never loss |

**Decided**: (c).

**Bounds** (settings; defaults in brackets): G, the grace period [7 days];
W, a writer's commit window [1 day]; S, list staleness plus clock skew
between devices [1 hour]. G > W + 2S must hold; the store refuses to run
GC otherwise. S for Google Drive and OneDrive is U until the real runs.

**Objects**: packs are immutable and get a random id, so a new upload is
always a new object. Each device writes only its own log segments, its
own condemnation record `gc/<device>.cond` and its own lease file.

**Writer rules**:
- W1. Reuse a chunk already in the store only if it sits in a pack that is
  listed, recorded in some log, and condemned in no condemnation record
  read in the writer's last refresh. Otherwise upload it again.
- W2. Write the packs, read each back, then write the log segment that
  records them and the entries, and read it back. The segment counts as
  committed once read back. If it cannot be committed within W of the
  refresh that W1 used (or of its packs' writes), drop the batch and redo
  it from a new refresh.

**GC rules** (one run by runner R):
- G1. Mark: read every device's log. If any chain has a gap or a segment
  that fails its signature or decryption, delete nothing in this run.
- G2. Removable: pack P is removable if every live chunk in P (live: named
  by a non-deleted entry in some device's latest log state) is also in
  another listed pack Q that is recorded in a log and condemned by nobody,
  counting R's own decisions made so far in this run. Packs are taken in
  a fixed order. Orphan packs (in no log) hold no known live chunk, so
  they are removable.
- G3. Condemn removable packs not yet condemned; withdraw packs that are no
  longer removable. Write R's record, read it back; a new condemnation's
  time is the moment of that read-back.
- G4. Delete P only if P has been in R's record for at least G and is
  removable in this run's fresh mark.
- G5. R takes its own condemnation times from its local state, never from
  reading its record back: a stale read could bring back a condemnation R
  had withdrawn.
- G6. After deleting P, R keeps P in its record for 2S, and never reuses
  or relies on P itself. A list up to S stale can still show P; without
  the record entry a writer would see P listed, logged and condemned by
  nobody, and reuse chunks that are gone (W1). Added 2026-12-16 after the
  simulator lost a chunk this way (seed 768 of `--cloud alone --gc 2
  --steps 1000`; test `a_deleted_pack_stays_condemned_while_lists_can_show_it`).
- C1 (log compaction, M3 step 7): every so many segments (64; the
  simulator 4) a device writes a snapshot of its log state at segment n:
  every entry, deleted ones too, with full chunk lists, and every pack its
  log recorded except those its own GC deleted. It deletes the segments
  and older snapshots that the snapshot covers only once the snapshot has
  been readable for S, so a list up to S stale shows the segments or the
  snapshot. The snapshot keeps packs the device no longer uses: another
  device may rely on a chunk in one (W1) without recording the pack, and
  a pack in no log is an orphan, removable (G2). The simulator checks each
  snapshot against the segments it covers while they exist, packs too.

**Why it is safe** (sketch; the simulator checks it, M3 step 5): say R
deletes P at time t, and chunk c in P is named by a committed entry.
- If the entry was committed before t - S, R's mark sees it (G1), so c is
  live and has a copy in a pack Q that R saw condemned by nobody (G2).
  Another runner can delete Q only after its condemnation of Q has
  existed for G. Had that condemnation existed before t - S, R would have
  seen it. So Q lives until after t - S + G > t + S, and whoever deletes Q
  then must in turn find c in another uncondemned pack.
- If the entry was committed after t - S, its writer refreshed after
  t - S - W (W2). R condemned P before t - G, so the condemnation was
  visible from t - G + S, which is before that refresh because G > W + 2S.
  The writer saw P condemned and relied on another pack, or uploaded c
  again (W1). The same argument then covers that pack.
- Two runners cannot each delete the pack the other relied on: each victim
  was condemned at least G before its deletion, which every runner sees.
- After a deletion, a stale list may show P for up to S more; P stays
  condemned on record for 2S (G6), so no writer or runner counts on it.
- The argument assumes a stale list hides only newly created keys, not a
  path it showed before and that was overwritten (A; the simulator's store
  models exactly this; checked per provider in the real-provider runs).

**Lease, advisory**: a runner lists `leases/`; if another device's lease is
unexpired, it skips this run. Otherwise it writes its own, waits, lists
again, and backs off if an unexpired lease that started earlier is there
(start: its expiry minus the lease length, by the writer's clock; ties:
smaller device id). It deletes its lease after the run. A slip in
any of this only means two runners at once, which the rules above make
safe. No call depends on a conditional write, so the D12 probe is not
needed for GC.

**Cost**: a chunk that GC has condemned is uploaded again rather than
reused (W1), and space comes back G after it became garbage.

**Would change if**: a provider's lists are stale for longer than S can
cover (then S grows, and with it G), or a simulator seed finds I6 broken.

---

## 2026-12-15 D17: M4 apps: daemon in the app, SAF rules in Rust, WorkManager over JNI

**Decided** (plan and labels in [plans/m4-apps.md](plans/m4-apps.md)):

1. The daemon runs inside the app. The Windows tray app starts it at
   launch and stops it at Quit; closing the window hides it to the tray.
   The Android app runs it while on screen.
2. One `App` per home in a process (`app/rust/src/shared.rs`). On Android
   the UI (through flutter_rust_bridge) and a WorkManager job (through
   JNI) share it, since an `App` holds the home lock.
3. Background sync on Android is a WorkManager job that calls Rust over
   JNI with no Flutter engine: every 15 minutes with a network, and a
   "sync now" job, expedited from Android 12. A job stops when every
   folder is idle and caught up, or after 8 minutes. No foreground
   service, so Android 15's `dataSync` cap never applies.
4. SAF folders go through `SafFs` (`crates/fs/src/saf/`). The Kotlin
   `SafBridge` makes single provider calls; the rules are in Rust, where
   `cargo test` reaches them with a fake provider. A move to another
   folder under another name renames in a private folder (the temp
   file's own, or one under `.syncmax/stage/`) and puts the file back if
   a later step fails. An empty folder is moved aside and checked again
   before the provider's recursive delete.
5. `Fs::keeps_mtime()`: false on SAF, where MediaProvider refuses to set
   file times. `set_mtime` there only checks the file exists; the next
   scan re-hashes a received file once and keeps the disk's time locally,
   with no new version.
6. The phone dials and the PC listens; pairing is `syncmax/pair/2`, and
   the QR holds the same text as the pasted code.

**Why 2**: an `App` locks its home. A job that opened its own `App` while
the UI had one would fail on the lock.

**Why 4**: SAF has no rename that refuses to replace, and its provider
changes names on its own (" (1)", FAT characters). The first draft put
these rules in Kotlin, where no test reached them, and it left a file in
the stage folder when the last move failed. In Rust the regression tests
failed first on the draft logic (V, `crates/fs/src/saf/tests.rs`). The
conformance suite passes 12 of 12 on real SAF on the API 34 emulator (V,
2026-12-15, 5.4 s, debug build).

**Why 5**: on the emulator, `futimens` on a SAF file descriptor failed with
"Permission to access file ... is denied" from MediaProvider (V,
2026-12-15). The file's owner is the storage provider, not the app.
`scan.rs` already treats a changed mtime with unchanged content as local
only (`set_file_mtime`, no seq bump), so no change goes out. The cost is
one extra hash per received file (A: not measured).

**Checked end to end** (V, `app/e2e/run.sh`, passed 2026-12-15 14:35, the
Windows debug app and the API 34 emulator on the same PC; times from its
log): the phone read the QR from a PNG of the PC's pairing page and paired
in 2 s; a file went PC to phone at once and phone to PC in 30 s, the
rescan interval, since SAF has no file watcher; with the UI's daemon
stopped a new phone file stayed put for 40 s, then a WorkManager job
synced it in 2.1 s and reported "synced". An earlier run showed the
15-minute periodic job doing the same on its own (logcat, 14:32). Not
checked: the camera scan (the emulator has no real camera), a real phone,
and a network between two machines.

**Would change if**: a phone's SAF provider moves a file onto an existing
name instead of refusing (U: only the emulator's provider was checked;
a real phone waits on the user), or WorkManager's 10-minute limit or
quota proves too short for a first sync of a large folder (U).

---

## 2026-12-14 D16: Bench for live tools: window before the change, two byte counts

**Decided**: two changes to the D2 method, both made for the Syncmax
adapter.

1. A tool that syncs on its own when a file changes is marked `live`. Its
   timed window opens before the harness makes the change. Other tools
   keep the window at the sync call, so their 2026-12-14 numbers stay
   comparable. Scenario 1 now builds the dataset beside `a` and moves it
   in, for every tool.
2. For a UDP tool the report shows the proxy's count and the tool's own
   count (iroh's `Connection::stats()`) for the same window. When they
   differ, the target check uses the tool's count.

**Why 1**: the harness hashes the expected tree (about 2 s on the full
dataset) between the change and the sync call. Syncmax finished during
that time, and the 4 KiB edit showed 138 bytes (V, first full run,
2026-12-14). The window now includes the harness's hashing for live tools,
so their seconds are an upper bound; the report gives that share.

**Why 2**: after b restarts, iroh sometimes reaches b on its own socket
instead of through the proxy. In scenarios 5 and 6 the proxy saw 1,200 and
2,400 bytes while iroh counted 35,481 and 506,747 (V,
`lab/results/2026-12-14-syncmax.md`). On the first connection the counts
match to the byte (V, scenarios 1 to 4). The cause is assumed to be iroh's
holepunching, which learns b's local address over the first connection
(A: not traced in iroh's code).

**Would change if**: the bench can turn holepunching off or route every
path through the proxy. Then the proxy is again the only counter, as D2
wants.

---

## 2026-12-14 D15: M2 engine design; a resolution bumps the resolving device's counter

**Decided** (details and labels in
[plans/m2-core-engine.md](plans/m2-core-engine.md), Design choices):

1. The engine is sans-IO: messages in, messages out, files through an `Fs`
   trait. The simulator runs the real engine and the real SQLite index.
2. History keeps whole files under `.syncmax/history/`, moved there by an
   atomic rename. Chunked history waits for M3's chunk store (PENDING).
3. Remote entries wait in a `needs` table and are compared with the local
   entry when applied, so a local edit scanned in between becomes a conflict.
4. **A resolution is a new version.** When a device resolves a concurrent
   pair (L, R) by picking content (edit beats delete, or a conflict), the
   result is `merge(L, R)` bumped by that device's counter. Equal content
   merges without a bump.
5. Chunk lists travel as splices against a named base, so renames and copies
   send no chunks.
6. Protocol Buffers through prost derive macros, length-prefixed frames, one
   QUIC stream per peer.
7. The mass-change guard trips at more than 1,000 changes, or more than 25%
   of a folder of at least 50 files.
8. The bench counts UDP bytes with a proxy and also records iroh's own byte
   count for the same window (D16).

**Why choice 4**: the plan first said every device resolves (L, R) to plain
`merge(L, R)`. The simulator broke that on seed 1 with 3 devices (V: test
`sim/tests/rules.rs`). A tombstone pair and an edit-beats-delete pair merged
to the same vector with different content. Equal vectors then hid different
files, and the devices never converged. With the bump, two devices that
resolve the same pair hold two versions with the same content. These meet
once more and merge with no new conflict copy. 20,000 simulator seeds pass
with this rule (V: release run 2026-12-14, 978 s, 12 threads).

**Cost**: a resolution done on two devices sends one extra small index
entry each. Version vectors grow by one entry per resolving device, which
they would gain at that device's next edit anyway.

**Would change if**: a proof or a simulator seed shows two bumped
resolutions that still collide. Then the resolution needs a content hash in
the version order.

---

## 2026-12-14 D14: Windows and Android first; iOS spike (e) moves to M7

**Decided**: build for Windows and Android now. The iOS File Provider spike
(M1 e) is built but not run, and moves to M7 (Apple platforms). M2 starts
without it. The plan already put Apple last, so no other milestone moves.

**Why**: the user said "IoS later, make it work on pc and android for now".
The spike needs a macOS runner, and this month's free Actions minutes look
spent (A, from job times; see PENDING). Waiting costs nothing.

**What it leaves open**: the iOS extension memory limit (about 20 MB, A) is
still the main risk for the shared Rust core. M2 should keep the core's
memory flat in file size (stream, fixed buffers), so the M7 check is likely
to pass. That is a design aim, not a measured fact.

**What would change this**: free macOS minutes coming back (monthly reset,
or a public repo), or a user asking for iPhone support early.

---

## 2026-12-14 D13: Flutter + flutter_rust_bridge confirmed (D4) on Windows and Android; keep u64 off hot bridge calls

**What ran** (V, [lab/results/2026-12-14-frb.md](../lab/results/2026-12-14-frb.md),
commit a878c3a): the flutter_rust_bridge 2.13.0 template on Flutter 3.50.3,
built in profile mode, on Windows 11 and on an Android 14 x86_64 emulator.
All tests passed on both.

**Found** (V, same run):
- A sync bridge call costs 0.33 us on Windows and 0.57 us on the emulator
  with `u32` arguments. With `u64` it costs about 2.4 to 2.6 times as much (0.84 and
  1.35 us), because Dart sees `u64` as a boxed `BigInt`.
- Heavy Rust work stays off the UI thread: during a 34 to 48 ms async call
  that chunks 64 MiB, a 5 ms Dart timer kept ticking (19 and 8 ticks). Inside
  the app the D11 chunker ran at 1,895 MiB/s on Windows, matching spike (b).
- Rust adds little to the app: 524 KB on Windows, 716 KB in the arm64 APK.
  Flutter's engine dominates (21.3 MB DLL; 11.3 MB `libflutter.so`). The
  arm64 release APK is 15.8 MB.
- The toolchain needed one workaround: Gradle could not install Flutter's
  pinned NDK 28.2 (the SDK's installer now hands off to the Android CLI,
  which reported "Package ndk not found"), so the app pins the installed
  NDK 30.0.16248370.

**Decided**:
- Keep D4: Flutter + flutter_rust_bridge.
- Bridge API rule for the app: pass `u32` or `i64` (a plain Dart `int`) and
  batch chatty calls; keep `u64` for values that need it and calls that are
  not hot.

**Not covered yet**: iOS (spike (e)); speed on a real ARM phone (U; the
emulator runs on the desktop CPU); system tray on desktop and a background
service on Android, which D4's "would change if" names (U, see
[PENDING.md](PENDING.md)).

---

## 2026-12-14 D12: OpenDAL stays (D6); never trust a backend's conditional writes without a probe

**Status**: partial result of spike M1 (c). Local stand-ins only; R2, a real
WebDAV server, Google Drive and OneDrive wait on test accounts
([PENDING.md](PENDING.md)).

**What ran** (V, [lab/results/2026-12-14-storage-local.md](../lab/results/2026-12-14-storage-local.md),
commit f159868): OpenDAL 0.60.0 against rclone v1.76.1's `serve webdav` and
`serve s3` on loopback, and the local disk. Each wrote 8 packs of 8 MiB, listed
them recursively, read them back, and wrote and listed 100 log entries of
1 KiB. All of that passed on all three, with no retries. Loopback times say
nothing about providers, so none are quoted here.

**Found**:
- **rclone's WebDAV server ignores create-only writes.** OpenDAL reports
  `write_with_if_not_exists` for WebDAV and sends `If-None-Match: *` on the PUT
  (V, its unit test in `opendal-service-webdav` 0.60.0 `src/backend.rs`). The
  second create-only write to one path still succeeded and replaced the first
  (V, this run). rclone's S3 server and the local disk refused it with
  `ConditionNotMatch` (V). Real WebDAV servers (Nextcloud, NAS boxes) are U.
- A recursive list returns directory entries on the disk and WebDAV (16
  entries for 8 packs) but objects only on S3 (8) (V). Code must filter by
  path, not count entries.

**Decided**:
- Keep OpenDAL (D6) for S3-compatible and WebDAV storage; the pack and log
  layout works unchanged on both.
- A capability flag says what the client sends, not what the server enforces.
  Where correctness depends on a conditional write, the engine first probes
  the target (write twice, expect a refusal) and treats a target that fails
  as dumb storage.
- That matters for the one shared object in the cloud peer layout,
  `leases/gc.lease` ([ARCHITECTURE.md](ARCHITECTURE.md)): on a server like
  this one, two devices could both take the lease. How the lease works
  without conditional writes is an open question for M3
  ([PENDING.md](PENDING.md)).

**Would change if**: Google Drive or OneDrive support in OpenDAL proves too
thin in the account-backed run (D6 names librclone as the runner-up).

---

## 2026-12-14 D11: Chunk sizes: FastCDC min 8, avg 32, max 128 KiB; chunk lists travel as splices

**Criteria (weight)**: a 4 KiB edit in the bench's 64 MiB file costs under
200,000 bytes on the wire, at the worst of 64 edit offsets (must, the target in
[ARCHITECTURE.md](ARCHITECTURE.md)); few index rows per GiB, for the scale
target of 1 million files (high); chunking plus hashing far faster than disks
(must); small files stay one chunk (medium).

All numbers are V, from spike M1 (b) run on 2026-12-14 at commit 54a2719
([lab/results/2026-12-14-chunker.md](../lab/results/2026-12-14-chunker.md)).
Edit cost is median / max over 64 offsets and three edits (overwrite, insert,
delete), with the changed run of the chunk list sent as a splice. "Full list"
sends the whole new list instead.

| Option (min / avg / max) | Edit cost, splice | Worst edit, full list | Chunks per GiB | Small files in one chunk | Chunk and hash, MiB/s (one core) |
|---|---|---|---|---|---|
| 4 / 16 / 64 KiB | 25 to 30 KB / 157 KB | 294 KB | 54,864 | 1,152 of 2,000 | 1,687 |
| **8 / 32 / 128 KiB** | **50 to 51 KB / 196 KB** | 263 KB | **26,864** | **1,744 of 2,000** | 1,878 |
| 16 / 64 / 256 KiB | 95 to 104 KB / 247 KB | 281 KB | 13,504 | 1,934 of 2,000 | 2,064 |
| Fixed 128 KiB blocks (Syncthing) | 131 KB for an overwrite (262 KB if it straddles two blocks); 34 to 66 MB after an insert or delete | 66 MB | 8,192 | all | not measured |
| Whole file, no chunking (simplest) | 64 MiB for any edit | 64 MiB | 1 per file | all | 3,905 (hash only) |

**Pick**: min 8, avg 32, max 128 KiB. It is the only size that meets the
target at every offset while keeping index rows at half of 16 KiB. Its median
edit (about 50 KB) is half of what Unison sent (92,957 bytes) and under a third
of Syncthing's (173,890 bytes) for the same edit (V, bench 2026-12-14).

**Also decided**: a file entry's chunk list travels as a splice (start, removed
count, new entries), never in full. The full list fails the target at every
size, and it grows with the file: a 10 GiB file at this size has about 270,000
entries, 10.7 MB per edit (computed from the measured 39 KiB mean chunk).

**Measured facts to keep in mind**:
- FastCDC's real mean chunk is about avg + min, not avg: 19.1, 39.0 and
  77.6 KiB on the 64 MiB file (V, 3,428, 1,679 and 844 chunks).
- Speed decides nothing on a desktop: one core chunks and hashes at
  1.6 to 2.0 GiB/s at every size, above a SATA SSD's read speed (about
  0.5 GB/s, A). Phone speed is U;
  measure it in the Android spike.
- 32 KiB's worst edit (196 KB) leaves little margin. The tail comes from long
  chunks near max; normalization level 2 or a lower max may trim it
  (U, suggestion in [PENDING.md](PENDING.md)).

**Runner-up**: min 4, avg 16, max 64 KiB. **Would change if**: the M2 scale
test shows twice the chunk rows costs little, and real workloads are heavy on
small edits in big files (databases, mailboxes); then 16 KiB halves the edit
cost.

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

## 2026-12-14 D9: License: MIT (the user's choice, 2026-12-17; MPL-2.0 was proposed)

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

**Decided** (2026-12-17): MIT, the user's choice when the repo went
public (commit b65dfad adds `LICENSE`). It also meets the criteria above
(open source, App Store, a hosted service later); it does not keep
others' changes open.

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
blocking on iOS or Windows. Flutter was not installed on the dev machine at
the time (V); that was setup, not a blocker. Installed and tested in D13.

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
| New Rust core on iroh, OpenDAL, FastCDC, BLAKE3 | Yes, by design | Rust, no GC; to measure in M1 | Full | Slowest | MIT (D9) | Libraries active (V, D5, D6) |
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
