# Changelog

Finished work, grouped by version, newest first.

## Unreleased

- A website in `site/`: a home page and documentation, plain HTML and CSS
  with no scripts and no outside requests. It goes online with each
  release (D49): see [plans/website.md](plans/website.md).

## 0.2.31 (2027-01-02)

- A device can be taken out of a folder (D62): the folder's Settings,
  Remove next to the device. Every other device then refuses it, once it
  has heard. It keeps its files. V: `crates/daemon/src/members.rs`,
  `crates/app/tests/members.rs`, `app/test/folder_settings_test.dart`.
- Activity says who removed whom.
- Devices on 0.2.30 and 0.2.31 do not swap member lists with each other.
  They sync on with the devices they know.

## 0.2.30 (2027-01-02)

- Several people in one folder sync directly (D61). Each pairs once, with
  a code of their own, with any PC in the folder; the devices then tell
  each other who is there. The PC that showed the codes can be off. V:
  `crates/daemon/src/members.rs`, `crates/app/tests/members.rs`, and by
  hand with a 0.2.29 device among two new ones, which syncs on.
- Activity says when a device joined.
- A phone's background sync ends once the devices that are there have
  everything. It waited out its time while any device was away.

## 0.2.29 (2027-01-02)

- History has an Activity page: files and empty folders added, changed,
  renamed, moved, deleted and restored, and devices paired, with the device
  and the time (D60). It starts with this version and keeps 90 days. V:
  `crates/index/src/activity.rs`, `sim/tests/activity.rs`,
  `app/test/history_conflicts_test.dart`.
- Old versions are on the second tab. A file's own history opens there.

## 0.2.28 (2027-01-02)

- The PC can get a folder from the phone: "Pair a phone", then "Get a phone
  folder" (D59). Works also on a PC without folders. The phone asks which
  folder to share, also when it has only one. V:
  `crates/app/tests/default_folder.rs`, `app/test/default_folder_test.dart`.
  Not tested on a real phone.
- The phone's button is now "Pair with a PC" (was "Join a PC folder").

## 0.2.27 (2027-01-02)

- An open photo or text file has a Details button (i): name, folder, type,
  exact size, the last change and the device it was made on, and a photo's
  size in pixels. V: `app/test/viewer_test.dart`. Pixels are "Unknown" for
  kinds Flutter cannot read, such as HEIC on Windows.

## 0.2.26 (2027-01-02)

- A taken name gets a number, like `photo (2).jpg`, when you rename, move
  or make a folder. Before, the app refused it (D58). It says which name
  was used. V: `sim/tests/moves.rs`, `crates/app/tests/moves.rs`,
  `app/test/files_arrange_test.dart`.
- "Keep both" names the copy `notes (2).txt`, not `notes 2.txt`. The same
  for a version put back with the command line.

## 0.2.25 (2027-01-02)

- Empty folders sync to all your devices (D57). Making, renaming, moving
  and deleting one reaches the others, from the app or from Explorer. A
  folder you made stays when its last file goes. V: `sim/tests/folders.rs`,
  `crates/app/tests/moves.rs`, random seeds with `--dir-ops`, and a run
  against the real 0.2.24 program.
- A device on an older version gets the folder too, with a small empty
  file named `.syncmax-folder` in it. The file goes once it is updated.
- After the update, folders that were already empty sync too.

## 0.2.24 (2027-01-02)

- Fixed: the Files page moved down when you went into a folder and back up
  when you left it. The path is now always there, also at the folder's
  top, so search, order and the list stay where they are (D56). The same
  in "Move to...". V: tests in `app/test/files_test.dart` and
  `app/test/files_arrange_test.dart` that failed before the fix.

## 0.2.23 (2026-12-31)

- A folder tree beside the files on the PC (D55). Click a name to go
  there, or the arrow to look inside without leaving. It opens up to the
  folder you are in and follows changes by itself. A window narrower than
  900 px has no tree. V: `app/test/files_tree_test.dart`,
  `crates/app/tests/files.rs`.
- On the PC, a folder you come back to is scrolled as you left it.
- Fixed: a big folder loaded its whole list at once when it opened. It now
  loads 200 items at a time as you scroll, as it was meant to (D24). V: a
  test that failed before the fix.
- Fixed: a photo opened near the end of what was loaded could fail to load
  the next ones. V: `app/test/viewer_test.dart`.

## 0.2.22 (2026-12-30)

- Fixed: opening Syncmax on Windows while it was already open, such as in
  the notification area, said "Syncmax cannot start". It now shows the
  window that is open. V: `scripts/check_start.py`, which failed on 0.2.21
  (D53).
- When Syncmax cannot start for another reason, the message leaves out a
  name that only means something in the code.
- Download for Android now downloads the app, on the website and in the
  README. Before, it opened the release page on GitHub. The file has the
  same name in every release: `syncmax-android-arm64.apk` (D54).

## 0.2.21 (2026-12-30)

- New folder, Rename and Move on the Files page (D52). New folder is a
  button on the PC, and in the phone's Add sheet. Rename and "Move to..."
  are in the menu of a file or folder. Several picked items move together,
  and F2 renames the one picked. The file's data is not sent again. V:
  `sim/tests/moves.rs`, `crates/app/tests/moves.rs`,
  `app/test/files_arrange_test.dart`.
- A name that is taken, or that Windows or Android cannot store, is
  refused with the reason, and nothing changes.
- An empty folder shows on the Files page of the device it is on. The
  others get it with its first file.
- Deleting a folder also removes the empty folders in it.
- Fixed: a file that another program holds open could end up in two places
  when Syncmax moved it on Windows. It is now left alone, and the app says
  so. V: a test that failed before the fix.
- Fixed: if you had removed a conflict copy from a device, and the same
  conflict came again, that device listed a file that nobody could send
  it. V: a simulator test that failed before the fix.

## 0.2.20 (2026-12-30)

- The Files page shows the path of a subfolder, such as `Syncmax > Photos
  > Goa`. A tap on any part goes there. V: a widget test (D51).
- Select several files and folders, then delete them, remove them from this
  device, download them, or share them from the phone. Press and hold on
  the phone; on the PC, click with Ctrl or Shift, or use Select in a menu.
  Ctrl+A, Escape and Delete work too. V: `app/test/files_select_test.dart`.
- On the phone, press and hold on a tile now selects it. The rest of its
  menu is under More.

## 0.2.19 (2026-12-30)

- An open Syncmax with nothing to do does much less. It wrote its status
  file 4 times a second, reading its whole list of files each time. It
  asked its database for work 20 times a second, and drew the same screen
  again every second. All three now happen only when something changed.
  V: tests that failed before the change, and measured (D50).

## 0.2.18 (2026-12-29)

- Fixed: an open folder with nothing to sync read its marker file about
  15 times a second. It now looks every 5 seconds, and always just before
  it changes a file. V: tests, and measured on the emulator (D48).
- Fixed: while the device that has new files was away, Syncmax started and
  threw away each waiting download 20 times a second. It now waits for
  that device, or for a change here. V: a test that failed before the fix.

## 0.2.17 (2026-12-28)

- Delete everywhere, in a file's or folder's menu on the Files page. It
  goes from all your devices, and each keeps a copy in History. V: tests
  (D47).
- Remove from this device, in the same menu, frees the space here and
  keeps the file on your other devices. It stays listed with a cloud; tap
  it to download it again. Another device must first confirm that it has
  the file, so both need this version. V: simulator and app tests (D47).
- Fixed: pairing could end with "Failed to bind sockets" on a busy device,
  and syncing then stayed off until the next start. V: a test that failed
  before the fix; 97 of 720 quick restarts hit it before.

## 0.2.16 (2026-12-28)

- On a PC, drag files and whole folders from Explorer onto the Files page
  or a folder card to copy them in. Nothing is replaced: a taken name
  gets a number. V: tests (D46).
- Fixed: a photo whose full path is 260 characters or longer showed only
  an icon on Windows. V: a test that failed before the fix.
- Fixed: a place that syncs already could be added again, or chosen for a
  folder another device shares. The first folder then stopped syncing.
  Both are now refused, with the folder's name. V: tests that failed
  before the fix.

## 0.2.15 (2026-12-28)

- The Files page updates by itself: new, changed and deleted files show
  within about a second of syncing, and the Reload button is gone. V:
  tests (D45).
- A file on its way shows as a placeholder with a ring that fills, then
  fades into the file. New, removed and moved files are animated. V:
  tests, and a 400 MB file from a PC to the app on the emulator (D45).
- Sharing files to Syncmax on a phone saves them at once when you have one
  folder. With more folders it still asks which one. V: tests (D44).
- Fixed: pressing Back while shared files were being saved could close the
  app's main page too. V: a test that failed before the fix.

## 0.2.14 (2026-12-26)

- On a phone, Add files now offers Camera, Gallery and Files. Gallery is
  one grid of photos and videos. Files no longer opens on the Syncmax
  folder, but in Downloads or where you last picked. V: tests, and by hand
  on the Android 14 emulator (D43).

## 0.2.13 (2026-12-26)

- On a phone, Add files asks where from: Photos, Videos, Take a photo or
  Files. Photos keep their name and location. V: tests, and by hand on
  the Android 14 emulator, 2026-12-26 (D41).
- A Windows download with each release, linked in the README. It runs on
  a PC without the Visual C++ runtime (A: tried on this PC only, D42).

## 0.2.12 (2026-12-26)

- Photos, text and Markdown open inside Syncmax. Photos zoom (pinch,
  double tap, mouse wheel) and swipe to the next one, or arrow keys on a
  PC. A file's menu has Open in another app, and Share on a phone. V:
  tests, and by hand on the emulator and Windows, 2026-12-26 (D40).
- On a PC, a click on a script such as a `.bat` in the Files page shows it
  and no longer runs it.

## 0.2.11 (2026-12-26)

- The Files page shows thumbnails of photos and videos, and an icon per
  kind for other files. It can show tiles instead of rows, sort by name,
  newest, largest or type, and search the folder with its subfolders. V:
  `crates/app/tests/files.rs`, `app/test/files_test.dart`, and sample
  photos and a video on the Android 14 emulator and on Windows (D39).
- Names sort without regard to case, as in Explorer.

## 0.2.10 (2026-12-25)

- When many changes from other devices are held back, the folder's card
  has Review changes: how many files would be deleted or replaced, which
  ones, and a button to let them through. V: `crates/app/tests/approval.rs`,
  `app/test/approval_test.dart`, and the Android 14 emulator against a
  Windows PC (D38).
- Such a yes covers only the changes shown. Before, one that was still
  being applied would also have let a later mass delete through (V: a
  simulator test that failed on 0.2.9's engine). No release had a way to
  say yes, so nobody was affected.

## 0.2.9 (2026-12-25)

- Fixed: 0.2.8 stayed on its logo on every phone. Its file held the Rust
  core of 0.2.7, because a failed Rust build did not stop the app build.
  A failed build now stops it (V: `lab/tests/test_build_tool_exit.py`),
  and `scripts/check_apk.py` opens each release APK as an update of the
  last one before it is published (V: 0.2.8 fails it, 0.2.9 passes).
- If the core cannot load, Syncmax says so on screen instead of staying
  on the logo (V: `app/test/start_error_test.dart`).
- The S in the logo stands straight, on every icon.

## 0.2.8 (2026-12-25)

- Notifications on Windows and Android, with a switch per kind: a new
  conflict, a folder that stopped, many changes held back, a new folder
  in sync. On Windows also a new version. They show only while Syncmax
  is not in front (V, D37; the running Windows app is hand check 20).
- Help in Settings: a diagnostic report with no names, paths or keys in
  it, to read, copy or save; a link to report a bug; on the PC the log
  folder. V: `crates/app/tests/notices.rs` checks the report against a
  real log full of names.
- Fixed: one folder missing at start, such as an unplugged drive, kept
  every folder from syncing. Now only that folder stops (V, the same
  test).

## 0.2.7 (2026-12-23)

- About in Settings: the version, what is new, and the licenses, with
  the 393 Rust crates inside the app (V, D36).
- Syncmax asks GitHub once a day for the latest version and tells on the
  home screen when a newer one has a file for this device: get it or skip
  it. It sends nothing about the user, installs nothing, and has a switch
  in About. V: `app/test/updates_test.dart` (with a local HTTP server) and
  `app/test/update_screens_test.dart`, and the Android 14 emulator with
  the real GitHub. U: the running Windows app (hand check 19).
- Release APKs no longer hold the builder's folders, which showed the
  user name (V: `scripts/build_apk.sh` and its scan).

## 0.2.6 (2026-12-23)

- A folder added on Android is named after its last part (`Syncmax`),
  not the encoded tree id `primary%3ADocuments%2FSyncmax`, and its card
  and settings show `Documents/Syncmax` instead of the `content://` URI.
  When no name is given and the default is taken, the new folder gets
  `Syncmax (2)` instead of a refusal the add flow had no way past (PC
  too). V: unit tests in `crates/daemon/src/places.rs` and
  `app/test/words_test.dart`. Folders added earlier keep their old name;
  rename them in the folder's settings.

## 0.2.5 (2026-12-22)

- Share to Syncmax on Android (V in widget tests, D35). In the gallery
  or any app, share one or more files to Syncmax and choose a folder:
  the files are copied into its top and sync at once, with the same
  rules as Add files (a taken name gets a number; nothing is
  replaced). Back cancels. V: 6 widget tests
  (`app/test/share_test.dart`), the page drawn light and dark, and the
  Android 14 emulator: files shared from the Files app arrived with the
  same SHA-256, and a second share of one became `name (2).png` with
  the first untouched. This also ran Add files' Android copy path. U: a
  real phone's gallery (hand check 18).

## 0.2.4 (2026-12-22)

- Add files from the app (V, D34). A folder's Files page has Add
  files: pick one or more files on the PC or phone, and Syncmax copies
  them into the directory shown, then syncs them at once. A file of
  the same name is never replaced: the copy becomes `photo (2).jpg`.
  Names Windows cannot store are fixed (`re:port?.txt` becomes
  `re_port_.txt`) or refused (`CON.txt`). A Receive only or missing
  folder refuses, with nothing written. V: 7 Rust tests on real folders
  (`crates/app/tests/upload.rs`), 2 name tests, 4 widget tests, the
  Files page drawn on PC and phone. U: the Windows and Android pickers
  by hand (hand check 17).

## 0.2.3 (2026-12-22)

- Startup and tray settings (V, D33, app settings step 1, second
  part). On Windows, Settings can start Syncmax when you sign in,
  optionally in the notification area with no window, and can make
  the close button quit instead of keeping Syncmax in the tray. The
  tray menu opens Settings.
- App settings page (V, D32, app settings step 1, first part). A gear
  on the home screen opens Settings: rename this device, see and copy
  its ID and port, pick System, Light or Dark, read what Syncmax sends
  (nothing to a server), leave all folders, or erase Syncmax from this
  device. Files in folders are never deleted. Devices paired earlier
  keep the name they know.
- Folder management (V, D30). See shared devices and last contact,
  rename a local label or stop syncing here while keeping the files.
  The CLI adds `folder devices`, `folder rename` and `folder remove`.
- History settings (V, D31). Keep versions 7, 30, 90 or 365 days, or
  forever, set a size limit, or Empty history, per folder and device.
  History was never pruned before; it now is, hourly. The CLI adds
  `history keep` and `history empty`.
- Fixed: joining a folder again after removing it here no longer sends
  deletes for files it lacks. Pairing sets the old index aside (D30).

- Network and power rules per folder (D29, folder options step 4, first
  part). A folder's Settings has Network and power: "Not on mobile
  data" (phone), "Not on metered connections" and "Only while
  charging". Each device keeps its own rules. A phone waits for Wi-Fi
  by default, folders made before this update included; a PC has every
  rule off. A folder whose rule is unmet waits as a paused folder does,
  its card says why ("Waiting for Wi-Fi", "Waiting for charging"), and
  it resumes on its own. Sync now runs one sync anyway. On Android the
  background job only wakes when the rules every folder shares are met.
  `syncmax folder rules` lists and sets them. V in
  `crates/app/tests/rules.rs`, the widget tests and the Android
  emulator; U in the running Windows app.
- Ignore patterns per folder (D28, folder options step 3). A folder's
  Settings has Ignored files: "Skip system files" (`.DS_Store`,
  `Thumbs.db`, `desktop.ini`, Office lock files and the like; on by
  default) and the device's own patterns in .gitignore syntax, such as
  `node_modules/`, `*.tmp` or `/build`, with a count of what the last
  scan left out. Each device keeps its own list. Ignored files stay where
  they are: they are not sent, changes from others are not applied to
  them, and changing the patterns deletes nothing on any device. A file
  that stops being ignored syncs like a new local file, with the usual
  conflict rules. `syncmax folder ignore` lists and changes the
  patterns. V in the simulator, the app and CLI tests and the widget
  test; U in the running Windows app.

## 0.2.2 (2026-12-20)

- Each folder can send only, receive only or sync both ways on this
  device (D27). A backup can keep files deleted elsewhere. The card
  counts skipped and unsent changes. Folder settings can undo local
  edits or make other devices match. Replaced files go to history.
  V in the simulator, `crates/app/tests/direction.rs` and
  `app/test/folder_settings_test.dart`. U on a real phone.

- New folders default to `Documents/Syncmax/<name>`, for Preview 1
  (D26, folder options step 1b). On a PC, Add folder opens a sheet:
  type a name and the folder is made under `Documents\Syncmax` (found
  with Windows' Documents known folder), or choose any folder as
  before. If OneDrive or Dropbox already syncs Documents, new folders
  go in `<home>\Syncmax` instead and the sheet says why. A folder
  received with "Use a code" goes in the same place under its own name,
  never into a folder that already holds files (`Notes (2)` then); the
  join page shows where and can choose another folder. On the phone,
  the folder picker opens at `Documents/Syncmax`, which the app makes
  first. V: 12 unit tests for the rules (`crates/daemon/src/places.rs`),
  2 app tests that add a folder and pair into the parent
  (`crates/app/tests/default_folder.rs`), 11 widget tests, the sheet
  drawn light and dark, and the picker start on the Android 14
  emulator; the PC end-to-end test (`pc_app_test.dart`, Windows build,
  2026-12-19) after its wait was fixed to let the add-folder sheet
  close first. Not checked: the Windows app by hand, the PC and
  emulator run (`app/e2e/run.sh`), and a PC whose Documents is really
  in OneDrive.
- Auto sync per folder, for Preview 1 (D25, folder options step 1). Each
  folder card has Settings, a bottom sheet with an Auto sync section:
  Live (as before) or Paused. A paused folder sends, applies and scans
  nothing and does no cloud work; its card says Paused and has Resume,
  and its sheet has Sync now, which runs one sync and leaves it paused.
  Pause all and Resume all in the app bar and the Windows tray menu.
  The setting is in `config.json`, so it survives a restart; the CLI
  has `folder pause` and `folder resume`. The phone's background job
  skips paused folders. A one-off sync (and the background job) now
  also waits until no peer has sent a frame for 1.5 s, so a peer still
  fetching is not cut off. The guard's state reads "Waiting for
  approval" instead of "Paused". V: `crates/app/tests/pause.rs` (a
  paused folder neither sends nor applies, Sync now syncs once, the
  setting survives a restart, the background job skips it, resume
  catches up, and a pause during a 64 MB fetch leaves no partial file),
  a CLI test that a paused folder writes nothing to a disk store and
  uploads after resume, 9 new widget tests, and the sheet drawn light
  and dark at phone and PC size. Not checked: the Windows tray item and
  the app by hand (PENDING, item 8).
- A files list per synced folder in the app (D24). Each folder card has
  Files and Open folder. Files lists one directory at a time, subfolders
  first, with each file's size, change time and the device that made
  it, and a line when a peer's newer version or delete is on its way.
  A file opens in its default app; its menu shows it in Explorer (the
  file selected) or the Files app (its folder, on Android), or opens
  its history. The list comes from the index through a new
  `syncmax-app` call, `list_files`, 200 items a page; a page never reads
  a subfolder's contents. Reading only: no upload, rename or delete.
  V: index tests for directories, pages, tombstones and non-ASCII
  names, and a test that every listing query searches the path index;
  a page at the top of a million-file folder took 0.3 ms (release,
  in-memory index, 2026-12-19); `crates/app/tests/files.rs` lists a
  real folder with the daemon running and stopped; 7 widget tests for
  the screen and both actions and 3 for the Explorer commands; the
  screens drawn light and dark at phone and PC size. Not checked:
  Explorer and the Android Files app by hand (PENDING, item 7).
- The remaining folder and app settings are planned. These include
  ignore patterns, network and power rules, and an update notice.
  Quick send and clipboard sync are planned for 0.4. See
  `docs/plans/folder-options.md`, `docs/plans/app-settings.md` and
  `docs/plans/quick-send.md`.
- History and conflicts in the app, for Preview 1 (D23, plan
  `docs/plans/history-and-conflicts.md`). Each folder card has a
  History button (kept versions by file, newest first, with a filter and
  Restore) and a Conflicts button (with the open count; per conflict,
  keep the file at the path, keep the copy, or keep both). Restore in the
  app replaces the current file, which goes to history first; the CLI
  keeps its "next to it" restore. Engine: `restore_over`, `conflicts`,
  `resolve` and `parse_conflict_name`; they move files only with
  `rename_noreplace`, record the result in one index transaction, and
  refuse (a new `Error::Refused`) when the folder is stopped, a file is
  being fetched, or the disk changed since the last scan. The daemon runs
  the app's calls on the folder's own thread (`Ev::Call`), and its status
  file counts open conflicts. V: simulator tests for restore and the
  three resolutions came first and pass (`sim/tests/rules.rs`, 26 of 26);
  1000 random seeds with the new actions (`--app-ops`, 2026-12-19) show
  0 failures over 1640 app actions; `crates/app/tests/history.rs` drives both paths on a real
  folder; 48 Flutter tests pass, including both pages light and dark at
  phone and PC size (2026-12-19). Not checked: the Windows app by hand
  (it builds only in the main checkout, see CLAUDE.md).
- `syncmax-releases` is deleted (D22): archived first, then deleted on
  2026-12-17 at the user's request. Its download links now fail (V:
  HTTP 404 for its v0.2.0 APK); the same APKs stay in syncmax's own
  Releases (V: v0.2.1's APK downloads without a login, HTTP 200). The
  0.2.1 entry below said it would never be deleted; that no longer holds.
- License: MIT, the user's choice on 2026-12-17 (commit b65dfad). D9's
  MPL-2.0 proposal is closed, and the open license question is gone
  from PENDING. The Rust crates declare MIT too (workspace `license` in
  `Cargo.toml`; V: `cargo metadata` lists only MIT).

## 0.2.1 (2026-12-17)

- The source repo is public (2026-12-17, MIT), so app builds now go to
  syncmax's own Releases (D22). v0.2.0 there is the latest release and
  its APK downloads without a login, byte for byte the one in
  `syncmax-releases` (V: same SHA-256, 2026-12-17). Release notes may now
  carry the changelog and source links. `syncmax-releases` takes no new
  builds and will be archived, never deleted, once Obtainium works with
  the new source. Docs: HANDBOOK's Release section, PENDING, SECURITY's
  reporting section.
  The 0.2.1 APK went to both repos: to `syncmax-releases` before D22
  reached this checkout, so Obtainium pointed there gets the new icon too.
- The app takes the Max family look (D21): Readmax's monochrome colors
  in light and dark (following the system), the system font, pill
  buttons, flat rounded cards, line icons with words, the app's name in
  text in the app bar (the S mark is the app icon only). One theme
  file, `app/lib/src/ui/theme.dart`, holds every
  color, gap and radius; the shared design language is written down in
  `docs/DESIGN.md` with its sources in the sibling repos. Every screen
  keeps its keys, texts and actions. New `test/screens_test.dart` draws
  each screen light and dark at phone and PC size over a fake Rust side
  (V: 18 cases pass, 2026-12-16); with `--dart-define=SHOTS=true` it
  saves screenshots to `app/build/screens/`.
- M3 step 10: real providers made ready (D20). An ignored test runs the
  never-online-together scenario against each target named in
  `SYNCMAX_CLOUD_TARGETS`, with `SYNCMAX_CLOUD_<NAME>_<OPTION>` per
  OpenDAL option; secrets reach the daemon as `$VAR` options; it searches
  every stored object for the file's name and content through OpenDAL
  and deletes its run folder. `scripts/cloud_real.sh` loads the
  gitignored `.env` (template `scripts/cloud-real.env.example`). V: the
  test passed with rclone's S3 and WebDAV servers named as targets
  (2026-12-16); real R2, WebDAV, Drive and OneDrive wait on the user's
  logins (PENDING item 7). Docs: D20, ARCHITECTURE's cloud format,
  SECURITY rows 1, 4 and 4b, the M3 plan's outcome.
- App builds are public in `vaibhavshiroorkar/syncmax-releases`; v0.2.0's
  APK is there, byte for byte the one in the private release (V: same
  SHA-256, downloads without a login). `scripts/scan_apk.py` checks an APK
  for keys, tokens, passwords and private addresses before it goes out;
  v0.2.0 had none (V, 2026-12-16). HANDBOOK's Release section has the steps.
- New app icon: a white S on a black rounded tile, drawn like Readmax's R.
  Android gets an adaptive icon with a themed (monochrome) layer; Windows
  gets it for the app and the tray. Sources in `app/icon/`;
  `scripts/make_icons.sh` makes every size.
  0.2.1 is the first APK with it: 0.2.0 still had Flutter's default
  blue logo (V: its launcher image), which Obtainium showed. The README
  pages show the icon too (`app/icon/icon-256.png`).
- The Android launcher label reads "Syncmax" (was "syncmax").

- First sync meets its target: bench scenario 1 at 7.26, 5.68 and 5.91 s
  (median 5.91 s) against 10.4 s; v0.2.0 gave 10.08 s in the same
  sitting (V, `lab/results/2026-12-16-syncmax*.md`). Measured first,
  stage by stage (`lab/results/2026-12-16-first-sync-profile.md`); fsync
  was not the main cost (D19). Four changes on the receive path:
  - The Windows case-twin query has a `COLLATE NOCASE` index, and the
    executor no longer re-decides queued needs while every job slot is
    taken (2.5 s of a first sync).
  - New files are placed in batches through `Fs::place_temps`, each still
    by rule 1, on 4 threads in `StdFs`, with one index commit per batch.
    `TempFile` is now `Any`.
  - A small file's chunks are requested before a big file's.
  - 256 files are assembled at once (was 64).
  Tests: the case-twin query plan, small files first, a `place_temps`
  conformance check on every Fs, and a simulator test that crashes the
  receiver at every call of a first-sync batch. Simulator seeds 0 to
  1999: 0 failed. The other five scenarios still meet their targets.
- The spike crates have their own `[workspace]` table, so
  `scripts/ci_local.sh` also passes in a worktree under
  `.claude/worktrees/`.
- `scripts/ci_local.sh` unsets git's repo variables first. Under the
  pre-push hook in a worktree, Flutter read this repo as its SDK, failed
  with "0.0.0-unknown" and overwrote the SDK's version file (repaired
  2026-12-16). CLAUDE.md says how to repair it, and how to push over
  HTTPS, since GitHub closed an SSH push during the 10-minute hook.
- M3 steps 8 and 9: the daemon syncs a folder through cloud stores.
  `syncmax cloud add NAME SCHEME [--folder NAME] [--opt KEY=VALUE]...
  [--gc]` adds a store (`fs`, `webdav`, `s3`, `gdrive`, `onedrive`); an
  option written `$VAR` is read from the environment when the daemon
  starts, so secrets stay in `.env`. One plain thread per folder and
  store owns the `CloudPeer`, which the folder's engine sees as one more
  peer; the store, its OpenDAL runtime and the cache are opened on that
  thread, and a store that fails to open stops the start. `syncmax
  status` shows one line per store, with `committed_upto` to compare with
  the folder's `local_seq`. OpenDAL sits behind the daemon's `cloud`
  feature, which only the CLI turns on: the app's build has no OpenDAL
  (V: `cargo tree -p syncmax_bridge`). New end-to-end tests run two homes
  that are never online together through a folder on disk, `rclone serve
  webdav` and `rclone serve s3` (secrets passed as `$VAR`), and search
  every stored byte for the file's name and content: 3 of 3 pass, 4 runs
  in a row (V: `cargo test -p syncmax-cli --test cloud`, 2026-12-16; the
  rclone ones skip with a message when rclone is missing). They found
  one engine gap: versions that came from a peer are not sent back to
  it, and when a whole batch was skipped the engine sent nothing, so a
  device that only received never moved its cloud peer's committed
  point. It now sends an empty batch with its progress (test
  `a_device_that_only_received_reports_its_progress`, failed first).
  After that engine change the step-7 seed sets pass again, 7,000 seeds,
  0 failed (V: `syncmax-sim` seed runs, 2026-12-16).
- M3 step 7: log compaction (D18 C1). Every 64 segments (the simulator:
  4) a device writes a snapshot of its log state: every entry, deleted
  ones too, with full chunk lists, and every pack its log recorded except
  those its own GC deleted. Once the snapshot has been readable for the
  list staleness S, the device deletes the segments and older snapshots
  it covers. A reader whose next segment is gone starts from the
  snapshot. The simulator's store checker compares each snapshot with
  the segments it covers while they exist, entries and packs; a build
  whose snapshots dropped a pack failed it at once (V: tried by hand,
  then reverted). New test `compaction_keeps_the_log_readable`. With
  compaction on, the step-6 seed sets pass again: 3,000 cloud-only runs
  of 1,000 steps (14,496 snapshots, 16,286 packs deleted), 1,000 mixed
  runs of 600 steps (4,829; 5,261), 2,000 cloud-only runs of 300 steps
  (3,072; 1,184) and 1,000 runs without a cloud, 0 failed (V:
  `syncmax-sim` seed runs, 2026-12-16).
- M3 step 6: cloud GC (D18). A run reads every device's log, condemns
  packs whose live chunks all sit in other uncondemned packs, withdraws
  condemnations that no longer hold, and deletes a pack once it has been
  condemned for the grace period and is still removable. An advisory
  lease (one file per device) keeps two devices from doing the same work.
  The simulator's random cloud runs now include stretches of a device
  online for a while, so whole uploads and GC runs happen in them. They
  found four bugs, each now with a test that failed first:
  - a pack write that failed with a transient error lost its chunks, and
    the segment then named chunks in no pack (I6;
    `a_failed_pack_write_does_not_lose_its_chunks`);
  - an entry whose chunk the engine could not read (an unplugged disk) was
    skipped for good; it now waits in the cache and is tried again each
    refresh round (`an_entry_the_engine_could_not_read_goes_up_later`);
  - that waiting entry was noted only after its segment was written; when
    the segment landed just before a crash and the restarted peer read the
    store before reconnecting, the entry was lost. It is now noted before
    the write and cleared when the device's own segment naming its path
    is read in (`long_seeds_that_once_failed`);
  - a gap in D18: right after a deletion, a stale list could still show
    the pack while the record no longer condemned it, and a writer reused
    chunks that were gone. New rule G6 keeps a deleted pack on record for
    2S (`a_deleted_pack_stays_condemned_while_lists_can_show_it`).
  The in-memory store now hides only newly created objects from stale
  lists, not overwritten ones (A, to check per provider).
  With every store fault, crashes and GC on, 6,000 seeds pass: 3,000
  cloud-only runs of 1,000 steps (GC on 2 of 3 devices; 16,183 packs
  deleted), 1,000 mixed runs of 600 steps (GC on all 3; 5,229 deleted) and
  2,000 cloud-only runs of 300 steps (GC on all 3; 1,189 deleted); 1,000
  seeds without a cloud still pass (V: `syncmax-sim` seed runs,
  2026-12-16).
- M3 step 5: the simulator gets a cloud. Each device runs a `CloudPeer`
  on one shared `MemStore` that loses writes, lists stale objects, fails
  calls and crashes mid-put. In `alone` mode no two devices are ever
  online together; in `mixed` mode they also link directly. A separate
  decoder checks the store after every step: I6 (every chunk in a
  committed log state is in a pack that exists) and I7 (each device's log
  chain is unbroken). Old seeds replay unchanged. 200 seeds each of
  `--cloud alone` and `--cloud mixed` pass (V: seed runs, 2026-12-16). The
  GC tests are written and marked ignored until step 6.
- M3 step 4: the `CloudPeer`. Toward the engine it is one more peer that
  speaks the existing frames, so the engine is unchanged; it uploads what
  the engine announces (D18 W1 and W2: reuse only uncondemned chunks, read
  back every pack and segment, commit within the window) and serves what
  other devices wrote, from a SQLite cache of what it read. Two engines
  that never run together converge through a `MemStore`, keep both sides
  of a conflict, and the store holds no name or content in the clear; a
  100-byte edit in a 900 KB file uploaded 94,229 bytes (V:
  `crates/store/tests/two_devices.rs`, 2026-12-16).
- M3 step 3: new crate `syncmax-store`. A five-call `Store` trait (list,
  get, get a range, put, delete; no conditional write); `MemStore` for the
  simulator with lost writes, stale lists, transient errors and crash
  points; `OpenDalStore` over OpenDAL 0.60; chunks sealed with
  XChaCha20-Poly1305 under a data key derived from the folder key; packs
  with their own sealed index; log segments sealed, signed and chained.
  Decode tests cover tampered, truncated, moved and forged objects (V:
  `cargo test -p syncmax-store`, 10 tests).
- M3 step 2: D18 settles the GC lease question from D12. GC follows rules
  that are safe for any number of devices running it at once, under
  stated bounds (grace G > commit window W + 2 x list staleness S); the
  lease only saves work. No GC code yet: the simulator test comes first.
- M3 step 1: the cloud peer build plan,
  [plans/m3-cloud-peer.md](plans/m3-cloud-peer.md), with its steps in
  PENDING.
- Shell scripts and git hooks now check out with LF endings
  (`.gitattributes`), so `ci_local.sh` and the pre-push hook work on a
  fresh Windows clone (V: a clone before the fix had CRLF scripts, after
  it LF). The lab code is formatted with `ruff format`, and `ci_local.sh`
  now checks the format.

## 0.2.0 (2026-12-15)

First app build, for testing: the Windows tray app and an Android APK
(64-bit ARM), released on GitHub so Obtainium can install it. The APK is
signed with this PC's debug key (A: fine for testing; a real signing key
later means one uninstall).

- M4 closed: the Windows tray app and the Android app pair by QR and sync
  a folder both ways on the emulator (V: `app/e2e/run.sh`, 2026-12-15).
  Step 10 docs: D17, ARCHITECTURE, SECURITY rows 16 to 18, HANDBOOK, the
  app README and the M4 outcome in its plan. The app's version is now
  0.1.0, in step with the workspace (it had Flutter's default 1.0.0).
- M4 step 9: an end-to-end test, `app/e2e/run.sh`. The Windows app and
  the Android emulator pair by the QR image and sync a file each way, the
  last one through a WorkManager job with the phone's UI closed (V:
  passed 2026-12-15). `sync_once` now tells "no device answered" apart
  from "the device went away".
- M4 step 8: the Android app. Folders come from the system folder picker
  and stay granted; the daemon runs while the app is open; WorkManager
  jobs sync in the background through Rust over JNI, every 15 minutes
  and on "sync now". The UI and a job share one daemon per home.
- M4 step 7: Android folders through the Storage Access Framework.
  `SafFs` (`crates/fs/src/saf/`) builds the never-lose-data file rules
  from single SAF calls, so they are tested in `cargo test` against a fake
  provider modelled on Android's; the Kotlin `SafBridge` and the JNI glue
  in `app/rust/src/android/` make the real calls. The Fs conformance
  suite passes 12 of 12 on the emulator through real SAF (V: 2026-12-15).
  Fixed: a file whose last move failed stayed in `.syncmax/stage`; it now
  goes back where it was. New: `Fs::keeps_mtime()`, false on SAF, where
  MediaProvider refuses to set file times. `ci_local.sh` now clippies the
  bridge crate for Android.
- M4 step 6: the Windows tray app. The release build shows a tray icon
  whose tooltip says how syncing stands; closing the window hides it and
  the daemon keeps running; a click on the icon brings the window back
  (V: by hand with a temp home, 2026-12-15). The right-click menu and Quit
  wait on a hand check by the user (PENDING).
- M4 step 5: the Flutter app in `app/` (Windows and Android targets),
  calling `syncmax-app` through flutter_rust_bridge 2.13.0; the bridge
  crate `app/rust` is a workspace member, so it shares the lockfile and
  the checks. Pages: setup, folders with status, pair a phone (QR), join
  with a code (camera, image or paste). `ci_local.sh` now runs `flutter
  analyze` and the app's unit tests. An integration test on Windows
  (`app/integration_test/pc_app_test.dart`) drives the real UI and Rust
  core: setup, add a folder, show the QR, a second app joins with the
  code, a file syncs each way, the folder shows "Up to date" (V: passed
  2026-12-15).
- M4 step 4: `syncmax-app` (`crates/app`), the API the app calls. An `App`
  holds its home's lock, runs the daemon in-process (start, stop, restart
  when folders or peers change), shows a pairing code through the running
  daemon's pairing inbox, joins a code from a device that only dials, lists
  folders with their status, and runs `sync_once` for a phone's background
  job (until every shared folder is idle, linked and caught up for 1.5 s,
  or a time budget ends, or no peer answers). A loopback test pairs a "pc"
  and a "phone" by code and syncs both ways, then through `sync_once`.
  Found by that test: the daemon left its dial loops running after a stop,
  holding the socket, so an in-process restart could not bind the port;
  the daemon now ends its tasks when it stops.
- M4 step 3: pairing both ways (`syncmax/pair/2`). The code now says
  whether the device showing it gives a folder (text ends in `/give`) or
  takes one, as in M2. Both sides swap names; the giver sends the grant. A
  dialer can send no address, so the other side never dials it (a phone).
  CLI: `pair listen [--folder NAME]` shares a folder, `pair dial CODE
  --path DIR` receives one. Loopback tests cover both directions; a second
  CLI end-to-end test pairs with a sharing code and syncs both ways.
- M4 step 2: `syncmax-daemon` (`crates/daemon`) holds the daemon, the home
  config, pairing and status files, moved out of `syncmax-cli`, which is now
  a thin command. The daemon takes a stop signal from its caller, a folder
  opener (so Android can give folders a SAF file system), and an inbox for
  pairing links while it runs. Library functions return values and leave
  printing and the home lock to the caller. The CLI end-to-end test passes
  unchanged.
- M4 step 1: the build plan for the Windows tray app and the Android app
  ([plans/m4-apps.md](plans/m4-apps.md)) and its steps in PENDING.
- M2 step 9: DECISIONS D15 (the M2 engine design; a resolution bumps the
  resolving device's counter) and D16 (bench method for live tools),
  SECURITY rows marked with what M2 built and what it verified, and the
  ARCHITECTURE status. The long simulator run is the 20,000 seeds of item
  5b; the million-seed gap is in PENDING.
- M2 step 8: a Syncmax adapter for the bench (`lab/syncbench/tools/syncmax.py`)
  and a UDP counting proxy. All six scenarios converge correctly on the full
  dataset (`lab/results/2026-12-14-syncmax.md`): the 4 KiB edit costs
  42,111 bytes, the rename 426 bytes, 100 of 100 deletes are recoverable,
  both conflict versions are kept, and the offline device converges in
  3.6 s. First sync takes 14.2 s against a 10.4 s target (gap in PENDING).
  The harness now opens the timed window before the change for tools that
  sync on their own (D16).
- M2 step 7: the `syncmax` command and daemon (`crates/cli`): `init`,
  `folder add`, `pair listen` and `pair dial`, `run`, `status`, `scan`,
  `history list` and `history restore`. The daemon runs each folder's
  engine on its own thread, scans on file-watcher events (and every 30 s),
  redials peers with backoff, and writes a status file per folder. An
  end-to-end test pairs two homes on loopback and checks first sync, an
  edit each way, a delete kept in history, a restart that catches up, and
  a restore.
- M2 step 6: `syncmax-crypto` (Ed25519 device keys shared with iroh,
  folder keys and the derived chunk-id key, signed device records, a
  SPAKE2 pairing handshake with key confirmation) and `syncmax-net` (an
  iroh 1.7.0 endpoint with relays, address lookup and port mapping off,
  length-prefixed frames, pairing over a link). Two endpoints on loopback
  pair and exchange frames in a test; a wrong code fails on both sides.
- M2 item 5b: files set aside after a peer answered "missing" for their
  chunks now converge. The set-aside is keyed by the exact version, not
  the path, and a set-aside file is fetched from another connected peer
  that has not answered "missing". Seeds 0 to 19999 then all pass in release (V, 2026-12-14, `--seeds 20000`: 978 s at 20 seeds/s on 12 threads, 50,097 crashes and 253 corrupted chunks injected).
- M2 step 5: `syncmax-engine`, the sans-IO sync engine: scan, index
  exchange with chunk-list splices, decide at apply time, conflict copies,
  edit beats delete, whole-file history with restore and pruning, the
  mass-change guard, the folder marker and Windows name holds. The
  simulator passes seeds 0 to 1999 with crashes, corrupted chunks,
  partitions and unplugged folders injected
  ([plans/m2-core-engine.md](plans/m2-core-engine.md), step 5).
- Private GitHub repo created; `main` and tag `v0.1.0` pushed.
- Spike M1 (b), chunking: FastCDC with keyed BLAKE3 measured on the bench
  dataset (`spikes/chunker`, results in
  [lab/results/2026-12-14-chunker.md](../lab/results/2026-12-14-chunker.md)).
  Chunk sizes set to min 8, avg 32, max 128 KiB, and chunk lists travel as
  splices ([DECISIONS.md](DECISIONS.md) D11).
- Spike M1 (c), local part: OpenDAL 0.60 writes, lists and reads packs and log
  entries on rclone's WebDAV and S3 servers and the local disk
  (`spikes/storage`, results in
  [lab/results/2026-12-14-storage-local.md](../lab/results/2026-12-14-storage-local.md)).
  Found that the WebDAV server ignores create-only writes (D12).
- Spike M1 (d): Flutter 3.50.3 with flutter_rust_bridge 2.13.0 calls Rust on
  Windows and on an Android emulator (`spikes/frb_hello`, results in
  [lab/results/2026-12-14-frb.md](../lab/results/2026-12-14-frb.md)). D4
  confirmed; bridge calls avoid `u64` on hot paths (D13).
- `scripts/ci_local.sh` runs every local check (lab pytest and ruff; fmt,
  clippy and tests for each spike crate; an iOS type-check), and a
  `.githooks/pre-push` hook runs it before each push.

## 0.1.0 (2026-12-14)

- Research: map of about 55 sync, send and phone-link apps in 10 kinds, with
  strengths, weaknesses and the gaps they all leave
  ([research/landscape.md](research/landscape.md)).
- Bench harness `lab/syncbench`: runs Syncthing, rclone bisync and Unison
  through six scenarios with a byte-counting proxy; results in `lab/results/`
  and [research/hands-on.md](research/hands-on.md).
- Plan, architecture, decision log and threat model for Syncmax
  ([plans/syncmax-plan.md](plans/syncmax-plan.md),
  [ARCHITECTURE.md](ARCHITECTURE.md), [DECISIONS.md](DECISIONS.md),
  [SECURITY.md](SECURITY.md)).
