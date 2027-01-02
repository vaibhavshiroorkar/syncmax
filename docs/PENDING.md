# Pending work

Open tasks, decisions and follow-ups. Finished items move to the Unreleased
section of [CHANGELOG.md](CHANGELOG.md). Milestones are defined in
[plans/syncmax-plan.md](plans/syncmax-plan.md).

## Waiting on the user

1. **Test devices**: which Android phone (and iPhone, if any) to use from M1.
2. **M1 spikes (a), (c)** each need something from you; the M1 section
   below says exactly what.
3. **Tray menu check (M4 step 6), about 30 seconds**: run
   `app\build\windows\x64\runner\Release\syncmax.exe`, right-click the
   Syncmax tray icon (it may sit under the ^ overflow), check the three
   items (Open, Pause all from D25, Quit), click Quit, and check the
   icon goes away.
4. **M4 setup-time check**: a non-technical tester sets up phone and PC
   sync in under 3 minutes (the M4 goal in plans/syncmax-plan.md). Needs a
   tester, a real Android phone and your OK to install a debug build on
   it. Also the first check of the camera QR scan and of a real phone's
   SAF provider.
   Partly done 2026-12-26: the user's Android phone paired with the
   installed 0.2.13 Windows app on Wi-Fi (V: the PC's status showed 0
   waiting files and 0 conflicts after contact). Still U: the camera QR
   scan (not noted how the code went over), the tester, the time taken.
5. **M3 real-provider check**: test-only logins in a `.env` in the repo
   root (gitignored; never in chat). Copy
   `scripts/cloud-real.env.example` and fill in what you have, dropping
   the other targets from `SYNCMAX_CLOUD_TARGETS`:
   - Cloudflare R2: account id (for the endpoint), a bucket, an API
     token's access key id and secret (A: R2 asks for a payment method
     even on its free tier; your call).
   - A WebDAV account (Nextcloud, Koofr or a NAS): endpoint URL, user,
     app password.
   - Google Drive: an OAuth client id and secret (Google Cloud console,
     free) and a refresh token for a test account.
   - OneDrive: an app registration's client id and secret (Azure portal,
     free) and a refresh token for a test account.
   Then run `bash scripts/cloud_real.sh` (or tell me the `.env` is ready).
   It writes under `<root>/syncmax-e2e-<time>/` and deletes it afterwards
   (on WebDAV the empty folders stay). This also covers M1 spike (c).
6. **History and conflicts on the Windows app, about 5 minutes**, once
   the branch is merged (the app builds only in the main checkout): in a
   synced folder, save a file twice, open History on its folder card,
   restore the first version, and check the file and that the other
   version is listed. For a conflict, edit one file on the PC and the
   phone while one is offline, then pick a side under Conflicts.
7. **Files list on the Windows app, about 3 minutes**, once the branch
   is merged: on a folder card, click Open folder (Explorer opens the
   folder); click Files, open a subfolder, go Back; click a file (it
   opens in its app); in its menu, Show in Explorer (Explorer opens with
   the file selected, also for a name with spaces or a comma) and History.
   On the phone, Open folder and a file's Show in Files app should open
   the Files app at that folder (A: not checked on a device or emulator).
8. **Pause on the Windows app, about 3 minutes**, once the branch is
   merged: open a folder's Settings, pick Paused (the card says Paused),
   save a file in the folder and check it does not reach the phone; in
   the sheet, Sync now (it goes across; the card still says Paused);
   Resume on the card. Then right-click the tray icon: Pause all (every
   card says Paused, the item now reads Resume all), Resume all. Quit
   and start the app with a folder paused: it is still paused.
9. **Default folder on the Windows app, about 3 minutes**, once the
   branch is merged: click Add folder; the sheet says
   `C:\Users\vaibh\Documents\Syncmax` (this PC's Documents is not in
   OneDrive). Type a name, check the path line follows it, click Add
   folder: the card shows `Documents\Syncmax\<name>` and Explorer has
   the folder. Open the sheet again and use Choose another folder: the
   picker works as before. On Use a code, the page says where a shared
   folder goes; pair with the phone's give code if handy, and check
   the folder lands in `Documents\Syncmax\<its name>`. If a PC with
   Documents in OneDrive is at hand, the sheet should name
   `C:\Users\<you>\Syncmax` and say why.
10. **Direction on Windows (D27, U)**. Pair a spare folder. Pick Send
    only on one device. Change a file on the other, check the skipped
    count, then make the devices match and check the other device's
    history. Switch the PC to Receive only. Edit a file on the PC,
    check the unsent count, undo it and inspect history. Turn on Keep
    files deleted elsewhere and delete a test photo on the phone. Check
    the PC keeps its copy after restarting.
11. **Ignore patterns on Windows (D28, U), about 3 minutes**, once the
    branch is merged: in a folder's Settings, scroll to Ignored files;
    add `*.tmp` and `build/`; save `a.tmp` and `build\x.o` in the
    folder and check the phone never gets them and the sheet's count
    says 2 items. Make `Thumbs.db` and check it stays local. Remove
    `*.tmp`: `a.tmp` reaches the phone. Type `[z-a` and check the
    sheet shows the error and keeps the old list. Quit and start the
    app: the list is still there.

12. **Network and power rules on Windows (D29, U), about 3 minutes**,
    once the branch is merged, on a laptop if one is at hand: in a
    folder's Settings, Network and power shows "Not on metered
    connections" and "Only while charging", both off. Turn on "Not on
    metered connections", then in Windows Settings, Network, Wi-Fi,
    your network's properties, set "Metered connection" on: within
    about 5 s the card says "Waiting for an unmetered network" and a
    file saved in the folder does not reach the phone. Sync now in the
    sheet sends it once. Set the network back to unmetered: the folder
    resumes on its own and the card says Up to date. On a laptop, turn
    on "Only while charging" and unplug it: "Waiting for charging";
    plug it in again: it resumes. Quit and start the app: the switches
    are as you left them.

13. **Folder management on Windows (D30, U), about 3 minutes**: in a
    folder's Settings, Folder lists the phone with "Connected, up to
    date". Rename the folder: the card shows the new name and the phone
    keeps its own. Remove it from this device: the files stay in the
    folder on both devices. Pair again into a new, empty folder: the
    files arrive and nothing is deleted on the phone.

14. **History settings on Windows (D31, U), about 3 minutes**: save a
    file twice in a synced folder on the phone, so the PC keeps a
    version. In the PC's Settings, History says "1 version". Pick 90
    days: no question. Pick 7 days: it asks first; Cancel keeps 90.
    Pick a 1 GB size limit and confirm. Empty history asks, then says
    "Nothing kept yet." and the folder's files are untouched. Quit and
    start the app: the choices are as you left them.

15. **App settings on Windows (D32, U), about 3 minutes**: open
    Settings from the gear. Rename this device: the app bar shows the
    new name, also after a restart. Copy the device ID and paste it
    into a note: it matches. Pick Dark, Light, then System: the window
    follows, and a restart keeps the choice. Try the Reset group only
    on a test home (start the app with `SYNCMAX_HOME` set to an empty
    folder, set it up, add a spare folder): Leave all folders removes
    the cards and keeps the files; Erase this device asks twice, then
    shows setup, and the spare folder's files are still there.

16. **Start with Windows (D33, U), about 5 minutes with a sign-out**:
    in Settings, turn on Start Syncmax when you sign in and Start in
    the notification area. Sign out and in: the tray icon appears and
    no window opens; Open shows it. Turn Keep syncing when the window
    is closed off: the close button quits (the tray icon goes). Turn
    Start with Windows off, sign out and in: Syncmax does not start.

17. **Add files (D34, U), about 5 minutes on the PC and the phone**:
    open a folder's Files page and press Add files (+ on the phone).
    Pick two files, one with the same name as a file already there:
    both appear, the second as `name (2).ext`, and they reach the other
    device. On the phone, also pick a photo from the gallery's tab in
    the picker.

18. **Share to Syncmax (D35, D44, U), about 3 minutes on the phone**: in
    the gallery, select two photos, Share, Syncmax. With one folder they
    are saved at once; with more, tap a folder. They appear in its Files
    page with their own names and reach the PC.

19. **About and updates (D36, U), about 2 minutes on the phone and the
    PC**: Settings, About shows the version. Check now says when it
    checked. What's new opens this version's page in the browser.
    Licenses lists `iroh`. After the next release, the phone's home
    screen says so within a day.

20. **Notifications and the report (D37, U), about 4 minutes on the PC
    and the phone**: close Syncmax to the tray on the PC, then rename a
    synced folder in Explorer. Within a minute Windows shows
    "stopped", with the Syncmax name and icon. Click it: the window
    opens. Rename the folder back: it syncs again. On the phone,
    Syncmax asks once for notifications. Settings, Help, Diagnostic
    report: read it, there are no names in it. Save it.

21. **Held changes on Windows (D38, U), about 3 minutes**: use a test
    folder with 80 small files, synced with the phone. Delete 60 of them
    on the phone. On the PC the card says "Waiting for approval: 60
    changes" and the files stay. Review changes, Let them through: they
    go, and History has all 60.

22. **The new Files page (D39, U), about 3 minutes on the phone and the
    PC**: open a folder with photos from the camera, press the tiles
    button. Photos and videos show themselves, upright, and scrolling
    stays smooth. Search for part of a name, then sort by Largest first.
    Close and open Syncmax: tiles and order are kept.

23. **Looking at files (D40, U), about 3 minutes on the phone and the
    PC**: tap a camera photo. Pinch and double tap zoom in, a swipe goes
    to the next photo, a tap hides the bar. Share it to another app. On
    the PC, use the arrow keys, and open a HEIC photo from the phone.
    Open a text file and a Markdown note.

24. **Add from the phone (D43, U), about 2 minutes**: in a folder's Files
    page tap +. Gallery asks once to read photos and videos (Allow all),
    then shows a grid: pick two and check that they arrive with their own
    names, not numbers. Files should not open on the Syncmax folder.
    Camera should add one new photo.

25. **The Windows download (D42, U), on another PC if you have one**: open
    the README's Windows link, unzip, and start `syncmax.exe`.

26. **Files that show by themselves (D45, U), about 2 minutes**: open a
    folder's Files page on the phone and copy a video into that folder
    on the PC. A placeholder with a filling ring appears, then the video.
    Nothing should jump, and no reload is needed.

## Preview 1: history and conflicts in the app (done 2026-12-19; hand check waits on item 6)

Plan: [plans/history-and-conflicts.md](plans/history-and-conflicts.md).
Done when: on the Windows app a user can see a folder's past versions of a
file and restore one, and can see open conflicts and pick which copy wins,
with widget tests passing and the screenshots drawn.

- [x] 1. Plan; steps here.
- [x] 2. Simulator tests for restore and the three resolutions (fail first).
- [x] 3. Engine: restore over the current file, list and resolve conflicts.
- [x] 4. Daemon: calls on the folder thread, conflict count in status.
- [x] 5. `syncmax-app` and bridge calls; bindings regenerated.
- [x] 6. History and conflicts screens; widget tests and screenshots.
- [x] 7. Docs and `ci_local.sh`.

Outcome (D23): the done-when holds in tests (V, 2026-12-19): the
simulator rule tests (26 of 26), 1000 random seeds with `--app-ops`
(seeds 300..1300: 0 failed, 1640 app actions ran, 1163 refused),
`crates/app/tests/history.rs` on a real folder with the daemon running and stopped, and 48 Flutter
tests with both pages drawn light and dark at phone and PC size
(`app/build/screens/`). Not yet seen in the running Windows app: it
builds only in the main checkout (item 6).

Follow-ups (suggestions, not started):
- A diff of the two sides of a text conflict (ARCHITECTURE rule 4).
- A notice when an edit beat a delete (rule 3).
- History against a disk budget the user can see, and pruning from the
  app (rule 2).
- The bridge returns every kept version at once. Page it if a folder
  keeps thousands (A: fine at hundreds; not measured).
- CLI commands for the same actions: `conflicts list`, `conflicts
  resolve`, and a restore that replaces. The engine has them; the CLI
  still restores next to the file and needs the daemon stopped.
- A crash after a file moves into `.syncmax/history` but before the
  index commit leaves it there with no history row: not lost, but not
  listed either (A: from reading the code; `apply_delete` has the same
  window since M2). A start-up sweep could list such files again.

## Upload (D34, D35; done 2026-12-22, hand checks wait on items 17 and 18)

Plan: [plans/upload.md](plans/upload.md).

- [x] 1. Add files on the Files page, PC and phone (0.2.4).
- [x] 2. Share to Syncmax on Android: share from the gallery or any app,
      pick a folder, and the files are copied in (0.2.5).

Follow-ups (suggestions, not started):
- Show progress for a large copy, and let it run off the folder's
  thread so sync does not wait.
- Share text and links (quick send, 0.4).
- Found 2026-12-22 on the emulator: a folder added on Android was named
  `primary%3ADocuments%2FSyncmax` (the tree URI's encoded id). Fixed
  in 0.2.6; V: seen on the Android 14 emulator, 2026-12-23.

## Files list in the app (done 2026-12-19; hand check waits on item 7)

D24. Done when: from each folder card a user can list the folder's files
and subfolders, open a file, show it in Explorer, jump to its history,
and open the folder, with widget tests, Rust tests and screenshots.

- [x] 1. Index: `list_dirs` and `list_files`, paged, skipping subfolder
      contents; tests, and a million-file timing test (`--ignored`).
- [x] 2. `syncmax-app` `list_files` and the bridge call.
- [x] 3. Host: open and show in folder (Explorer; Android `ACTION_VIEW`).
- [x] 4. Files page, folder card buttons, history for one file; tests
      and screenshots.
- [x] 5. Docs and `ci_local.sh`.

Follow-ups (suggestions, not started):
- [x] Case-blind order, other orders, thumbnails, tiles (D39, 2026-12-26).
- [x] A search box over the whole folder (D39, 2026-12-26).
- [x] Photos, text and Markdown inside the app (D40, 2026-12-26).
- PDF and video inside the app, after comparing libraries
  (tech-decision).
- The same view for old versions in History and both sides of a conflict.
- Links from one note to another, and a note's own pictures from the
  folder (D40 shows their description).
- Hold the search off the folder's own thread if it slows syncing on a
  phone (U, not measured).
- List files that arrive new from a peer (a need with no entry yet) as
  "on its way", not only once applied.
- Folder sizes and item counts: a sum over every file under it, so it
  needs a stored total to stay fast at a million files.
- M6: a Download action on files whose `local` is false.
- Check Android's Open folder and Show in Files app on a real phone:
  whether the Files app answers `ACTION_VIEW` of a directory may differ
  by maker (A).

## Folder options (planned 2026-12-19; all steps done 2026-12-22, hand checks wait on items 8 to 14)

Plan: [plans/folder-options.md](plans/folder-options.md). The user asked
for auto sync (live, or paused) and a sync direction per folder. The plan
adds the rest a folder needs. Each step runs in its own session, one at a
time, after the files-list session (all of them edit the folder card).
All four steps go into Preview 1 (the user's call, 2026-12-19).

- [x] 1. Folder settings sheet: auto sync and pause, Pause all.
      Outcome (D25, 2026-12-19): a gate per folder in the daemon, the
      setting in `config.json`; no engine change. V: Rust tests in
      `crates/app/tests/pause.rs` and `crates/cli/tests/cloud.rs`, widget
      tests and screenshots; with the gate disabled both app tests fail.
      Not yet seen in the running Windows app (item 8).
      Follow-ups (suggestions, not started):
      - Android, live in the background: an opt-in `dataSync`
        foreground service with a lasting notification (Part 1 of the
        plan; check Android 15's 6-hour limit first).
      - Tell the other device why the link closed, so it shows "paused
        on DESK-PC" instead of "Waiting for DESK-PC" (D25, point 8).
      - A paused folder's card could show what waits to go out (a scan
        count) without syncing it.
- [x] 1b. Default folder `Documents/Syncmax/<name>` on PC and phone
      ([plans/app-settings.md](plans/app-settings.md), "Default
      folder"), with "Choose another folder".
      Outcome (D26, 2026-12-19): `places::default_parent()` in the
      daemon (Documents known folder; `<home>\Syncmax` when OneDrive or
      Dropbox syncs Documents), an add-folder sheet on the PC, pairing
      into the parent by the folder's name (`Offer::TakeInto`), and the
      phone's picker opening at `Documents/Syncmax`. V: Rust unit and
      app tests, widget tests, the Android 14 emulator. Not yet seen in
      the running Windows app (item 9).
      Follow-ups (suggestions, not started):
      - Detect tools that sync Documents in place (Google Drive's
        folder backup), or read OneDrive's registry keys for every
        business account (D26, point 2).
      - Android 10: make `Documents/Syncmax` through MediaStore, since
        `mkdirs` needs Android 11 (D26, point 5).
- [x] 2. Direction. Send only, Receive only and Keep files deleted
      elsewhere (D27, 2026-12-20). V in 9 direction scenarios, the
      app test, the CLI loopback test and the Flutter widget tests.
      All 1,000 seeds with `--direction-ops --app-ops` passed, as did
      64 with `--direction-ops --cloud mixed --gc 1`. Both runs started
      at seed 0. See item 10 for the Windows hand check.
- [x] 3. Ignore patterns (D28, 2026-12-20). Gitignore patterns per
      device in the folder's index, a "Skip system files" switch (on by
      default) and an editable list in the folder's settings sheet, plus
      `syncmax folder ignore`. Ignored paths are not scanned, sent or
      applied, and nothing is deleted when patterns change. V in 14
      simulator scenarios (`sim/tests/ignores.rs`, 2 in `sim/tests/cloud.rs`;
      written first, 11 of 12 failed before the engine change), the app
      test with real files (`crates/app/tests/ignores.rs`), the CLI test,
      and the widget test. Seed runs from seed 0 with `--ignore-ops`:
      1,000 seeds alone, 1,000 with `--direction-ops --app-ops`, 200 with
      `--cloud mixed --gc 1` and 200 with `--cloud alone --gc 2`: 0 failed
      (V, 2026-12-20). The combined run first failed seeds 866 and 918:
      `set_ignores` scanned after its commit, so a crash in that scan hid
      a released change from the simulator. It now commits and only asks
      for a scan. 1,000 plain seeds still pass.
      See item 11 for the Windows hand check.
      Follow-ups (suggestions, not started):
      - Android's SAF walk still lists an ignored directory before
        skipping it; prune it there too if big trees show up.
      - A synced include file of shared patterns, if people ask (D28).
- [x] 4. Network and power rules, history settings, folder
      management, in the order the user picks (network and power
      first, then folder management and history settings).
  - [x] 4a. Network and power rules (D29, 2026-12-20). Per folder and
        device: not on mobile data, not on metered connections, only
        while charging; a phone waits for Wi-Fi by default. An unmet
        rule holds the D25 gate, the card says why, and the folder
        resumes on its own. Windows reads WinRT (`windows` crate,
        already built for iroh); Android pushes the state from Kotlin
        over JNI; WorkManager constraints follow the rules every live
        folder shares; `syncmax folder rules`. V: 3 app tests in
        `crates/app/tests/rules.rs` (a rule broken mid-fetch leaves no
        partial file; with the rule check removed from the gate, 2 of
        them fail), 5 unit tests in `crates/daemon/src/rules.rs`, the
        widget tests, screenshots, and the Android 14 emulator
        (`app/e2e/rules.sh`: charger and Wi-Fi flipped with `adb`, the
        folder waited and resumed; the job constraints matched). See item 12 for the Windows
        hand check.
        Follow-ups (suggestions, not started):
        - Small changes on mobile data (a size threshold, the plan's
          "Wi-Fi only for big transfers"); needs per-file gating in the
          engine.
        - WinRT change events instead of the 5 s poll on Windows.
        - Hide "Only while charging" on a PC with no battery.

  - [x] 4b. Folder management (V, D30, 2026-12-21). Rename the local
        label, remove a folder here while keeping files, and see each
        paired device and its last contact. See the management tests in
        `crates/app/tests/rules.rs` and `app/test/folder_settings_test.dart`.
        Fix (V, 2026-12-22): joining again after a remove reused the old
        index and sent deletes; pairing now sets it aside (D30).
  - [x] 4c. History settings (V, D31, 2026-12-22). Keep days or
        forever, a size limit, Empty history, and pruning that runs at
        all (it never did). See `sim/tests/history.rs`,
        `crates/app/tests/history.rs` and
        `app/test/folder_settings_test.dart`. Hand check: items 13 and 14.

## App settings (planned 2026-12-19, step 1 done 2026-12-23)

Plan: [plans/app-settings.md](plans/app-settings.md). The standard
app-wide options (G1 to G15): device name, devices list, theme, start
with Windows, notifications, network, storage, updates, diagnostics,
reset, update notice and in-app update, and later cloud storage,
recovery phrase and language. Runs after the folder options. Release
split accepted by the user on 2026-12-19: Preview 1 gets G1, G2 (list
and rename), G3, G4, G5, G9 (with the update notice), G10, G11, G15.

- [x] 1. Settings screen: G1, G3, G4, G9, G11, G15. Built here in
      three parts:
  - [x] 1a. Page, G1 (rename, ID, port), G3 theme, G11 privacy, G15
        reset (D32, 2026-12-22). Hand check: item 15.
  - [x] 1b. G4: start with Windows, start minimised, close to tray or
        quit; Settings in the tray menu (D33, 2026-12-22). Hand check:
        item 16.
  - [x] 1c. G9: version, what's new, licenses, the update check and
        its home-screen notice (D36, 2026-12-23). Hand check: item 19.
        Follow-up (suggestion, not started): the licenses of the Android
        libraries Gradle adds (CameraX, the barcode reader) are not on
        the page.
- [x] 2. Notifications (G5) and diagnostics (G10) (D37, 2026-12-24).
      Hand check: item 20.
- [x] Let the user approve changes the mass-change guard holds, in the
      app (D38, 2026-12-25). The CLI still cannot, see "CLI and daemon
      follow-ups". Hand check: item 21.
- [ ] Watch a folder again when it comes back (an unplugged drive).
      Until the next start, its local changes are found by the scan every
      30 s only (D37).
- [ ] 3. Devices list (G2), then remove with key rotation (tests
      first).
- [ ] 4. Network, phone and storage (G6, G7, G8).
- [ ] 5. In-app update (G16): release signing, Android signing key, a
      Windows installer (a zip ships since D42), then the updater.

## Follow-ups of the live files list (D45)

- History and Conflicts still read their list once, when they open.
- A file another app puts in the folder on a phone shows after the next
  scan, up to 30 s: Android tells Syncmax nothing about such files.
- A folder inside a synced one, or around one, can still be added (V:
  `Config::check_free` compares whole places only). Both then sync the
  inner files. Decide whether to refuse it: the default for new folders,
  `Documents/Syncmax/<name>`, is inside a synced `Documents/Syncmax`.
- "Open in another app" and "Show in Explorer" for a path of 260
  characters or more were not tried (U).
- A file dragged out of a zip or a mail is not taken: only real files on
  the disk are (D46).

## Delete from the app (D47): what is left

- A device that syncs with a cloud only cannot use Remove from this
  device: the cloud peer is not asked whether it holds a file. Its
  committed log could answer that.
- The photo viewer has no delete.

## A file explorer in the app (the user asked on 2026-12-30)

"Should we consider putting a file explorer for easier navigation, like
cloud drives have?" The user chose the first two (D51).

- [x] A path at the top to jump back up (`Syncmax > Photos > Goa`).
- [x] Select several files: delete, remove, download, share.
- [x] New folder, rename, move (D52, 0.2.21, after the user's yes). Left:
      a rename that changes capital letters only is refused (rename
      twice), and renaming a big folder makes the other devices ask first
      (rule 5).
- [x] On the PC, a tree of folders on the left (D55, 0.2.23). Left:
      dropping files or picked items onto a folder of the tree.

## Asked on 2027-01-02 (in this order, a release each)

What exists today is V: read in the code on 2027-01-02.

- [x] 1. **Names with (2), (3)** (D58, 0.2.26).
- [x] 2. **Details in the preview** (0.2.27).
- [x] 3. **The PC gets a phone's folder** (D59, 0.2.28).
- [x] 4. **A full activity log** (D60, 0.2.29).
- [x] 5. **Several people in one folder** (D61, 0.2.30), and
      taking a device out (D62, 0.2.31). Left: a new folder key, so it
      also works for folders with a cloud store (SECURITY.md row 8).

## Asked on 2027-01-02, second list (planned, not started)

The user: "add all these in plan since we don't have enough usage to
complete it right now". Nothing here is built. The order is a proposal:
small fixes to what is there first, then new abilities.

Cleaner home and steadier screens:

- [ ] 1. **Cleaner folder cards on the home screen.** Take Open folder off
      the card; it stays in the files page. The conflict icon moves into
      the files page too. To settle: how home still hints that a folder
      has conflicts, since they need the user (a word in the status line,
      say).
- [ ] 2. **Nothing shifts on an action.** Go through every page and press
      everything: no row, button or text may move because of a tap, a
      message or a status change. Keep a list of what moved. Add a widget
      test for each fix that compares positions before and after.
- [ ] 3. **The More menu opens next to its button**, on phone and PC, and
      stays on the screen near an edge.
- [ ] 4. **Toggles have a wrong-looking colour for a moment.** Find the
      cause first (U: perhaps the colour animation between on and off, or
      the disabled colour while saving). Check light and dark.
- [ ] 5. **Clearer sections in all settings**: dividers and headings, the
      same in the folder's Settings and the app's Settings.
- [ ] 6. **Show the devices of a folder that are active now.** The folder's
      Settings already lists all its devices with their state. To do: show
      the connected ones where the user looks first (the files page).

Files:

- [ ] 7. **One Delete, and it deletes everywhere.** Take "Remove from this
      device" out of a file's menu, the pick bar and the viewer. Whoever
      wants to keep a file downloads a copy first (item 8), so build that
      one before. This replaces the two options of D47. To settle: files
      already removed from one device must still show and download. The
      folder's own "Remove from this device" in Settings stays: it is the
      only way to stop syncing a folder.
- [ ] 8. **Download to the Downloads folder**: saves a copy outside the
      synced folder, for one file or several. Android: MediaStore
      Downloads needs no permission from Android 10 on; Android 7 to 9
      need another way (A: not checked here). A taken name gets a number
      (D58).
- [ ] 9. **Hold longer to drag and drop.** A hold still selects, as now;
      going on holding, then moving, drags the file or the selection onto
      a folder, which moves it (D52). Also covers dropping onto the tree,
      left over from D55.

## Small things seen on 2026-12-28

- While a paired device is away, Syncmax tries to reach it every 2 to 5 s
  (V: read in `daemon.rs`, `BACKOFF_MAX` and `DIAL_TIMEOUT`). What that
  costs a phone's battery is not measured (U).
- A wrong pairing code shows "Pairing failed: AnyhowException(...)": the
  type name should not show.

## Quick send and clipboard (0.4, planned 2026-12-19, not started)

Plan: [plans/quick-send.md](plans/quick-send.md). The user moved
share-sheet send (text, images, any file, from the gallery or Explorer)
and clipboard sync (off by default) to 0.4 on 2026-12-19. Share links
stay in 0.7.

- [ ] 1. Send and receive between paired devices, resume after a drop;
      tests first.
- [ ] 2. Android share target and device picker; text as a
      notification.
- [ ] 3. Windows right-click send and the in-app Send button.
- [ ] 4. Clipboard sync, off by default.

## Pairing, devices and archive (planned 2026-12-19, not started)

Plan: [plans/pairing-and-backup.md](plans/pairing-and-backup.md).

- [ ] 1. Device type in pairing and the devices list.
- [ ] 2. Nearby pairing with a 6-digit confirm.
- [ ] 3. Pair once per group (membership log; tests first).
- [ ] 4. 3-device simulator scenario and end-to-end test.
- [ ] 5. Archive role (simulator tests first).

## M3: cloud peer (done on stand-ins 2026-12-16; real providers wait on item 5)

Plan: [plans/m3-cloud-peer.md](plans/m3-cloud-peer.md). Done when: two
devices that are never online together converge through the local WebDAV
and S3 stand-ins and a local folder; the simulator shows GC never deletes a
chunk a device still needs, across many seeds; the real-provider check is
listed as waiting on the user; the docs say what is verified.

- [x] 1. Plan; steps here.
- [x] 2. GC design settled (D18) before any GC code.
- [x] 3. `syncmax-store` base: Store trait, MemStore with faults,
      OpenDalStore, crypto, pack and segment formats.
- [x] 4. CloudPeer upload and download, SQLite cache.
- [x] 5. Simulator: cloud world, faults, I6, GC tests written first.
      Run seeds with `cargo run --release -p syncmax-sim -- --cloud alone`
      (or `mixed`), `--gc N` for GC on the first N devices, `--steps K`.
- [x] 6. GC and the advisory lease; long seed run. D18 gained rule G6.
- [x] 7. Log compaction (snapshots), D18 C1.
- [x] 8. Daemon and CLI; end-to-end on a local folder.
- [x] 9. rclone WebDAV and S3 stand-ins (no bench scenario: see the plan).
- [x] 10. Real providers ready; docs (D20).

Outcome: [plans/m3-cloud-peer.md](plans/m3-cloud-peer.md), "Outcome".
Everything in the done-when is met on the disk, WebDAV and S3 stand-ins;
the real-provider run is item 5 above.

M3 follow-ups (suggestions, not started):
- A snapshot keeps the record of every pack its device's log recorded,
  so packs another device's GC deleted stay listed in it for good (about
  44 bytes per chunk). Dropping them safely needs "absent from lists for
  longer than S" tracking (A: small until there is heavy churn on several
  devices).

## M4: Windows tray app and Android app (done 2026-12-15)

Plan and outcome: [plans/m4-apps.md](plans/m4-apps.md); finished steps are
in the CHANGELOG. Still waiting on the user: items 3 and 4 above.
Follow-ups found in M4 (suggestions, not started):
- `.syncmax/stage` leftovers after a crash are never moved back or
  wiped (A: rare; a crash between the two SAF calls of a move).
- Measure the one extra hash per received file on SAF (D17 why 5).
- A file made on the phone waits up to 30 s for the rescan while the app
  is open; a SAF content observer could cut that (U: whether
  externalstorage notifies on tree changes).

## Website (built 2026-12-28, online since 2026-12-29)

Plan and the steps to publish: [plans/website.md](plans/website.md).

- [x] 1. Home page and help guide in `site/`.
- [x] 2. The user looked at the pictures and said yes (2026-12-28).
- [x] 3. The user did the hosting steps in the plan (2026-12-29).
- [x] 4. The README and the repo's About box link to the site.
- [x] 5. At the first release after 0.2.18: see that `site.yml` publishes
      (V, 2026-12-30: the 0.2.19 release started it, and it succeeded).

The pages were written at 0.2.14 and match the changelog up to 0.2.17.
"Remove from this device" names two things in the app: a file's menu
frees space, and a folder's Settings stops syncing it (seen 2026-12-29).
The guide tells them apart; two names in the app would be clearer.

## Releases (suggestions, not started)

- A real Android signing key. v0.2.0 is signed with this PC's debug key,
  so only builds from this PC can update it; moving to a real key later
  means one uninstall. The key must stay out of git (`.gitignore` covers
  `*.key`; a `.jks` keystore needs adding).
- A release workflow that builds and attaches the APK, so a release does
  not depend on this PC. Free on a public repo's standard runners (A).
- Done 2026-12-23: release builds no longer hold the builder's folders
  (`scripts/build_apk.sh`; V: a test build had none, and the scan now
  fails on them). Every APK up to 0.2.6 shows the user name in Rust
  panic paths and one Flutter address.

## M2: core engine, desktop to desktop (done, gaps below)

Plan: [plans/m2-core-engine.md](plans/m2-core-engine.md). Done when: two
instances on this PC sync over iroh, pass all six bench scenarios with the
ARCHITECTURE targets met (or the gaps recorded), and the simulator runs many
seeds without breaking a never-lose-data rule. Windows only; Android joins
in M4 (D14).

- [x] 1. Workspace, `syncmax-types`, `syncmax-chunker`.
- [x] 2. `syncmax-fs`: Fs trait, safe write, names, marker, MemFs with audit.
- [x] 3. `syncmax-index`: SQLite schema.
- [x] 4. `sim`: harness, faults, invariants I1 to I5, scripted rule tests.
- [x] 5. `syncmax-engine`: scan, exchange, resolve, executor, history, guard.
- [x] 6. `syncmax-crypto`, `syncmax-net`: keys, pairing, iroh transport.
- [x] 7. `syncmax-cli` and daemon, watcher, end-to-end test.
- [x] 8. Bench adapter and UDP proxy; run six scenarios; compare targets.
- [x] 9. Long simulator run; DECISIONS D15 and the other docs.

M2 gaps against its "done when" (2026-12-14; first sync closed 2026-12-16,
D19):

- [ ] **Million simulator seeds**: 20,000 ran (978 s, 12 threads). A
      million takes about 14 hours here. Next step: an overnight run in
      the background, or split across days by seed range.
- [ ] **Bench proxy misses traffic after a reconnect** (D16): iroh
      sometimes reaches b directly. On 2026-12-16 it also happened from
      the start: in 2 of 4 full runs the proxy counted 0 bytes in every
      scenario (`lab/results/2026-12-16-syncmax-before.md`, `-run2.md`).
      Next step: find out how to keep every path on the proxy
      (holepunching off, or b's real address hidden).
- [ ] **Scenario 6 is close to its 5 s target**: 1.87, 3.37 and 4.64 s in
      the three runs of 2026-12-16, and 5.0 s in one profiled run. b
      applied its 110 files within about 1 s of starting (V, profile),
      so the spread is in reconnecting (A: a's dial backoff, up to 2 s,
      `BACKOFF_MAX` in `crates/daemon/src/daemon.rs`). Next step: time
      b's start, the first dial and the hello in that scenario.

## First sync follow-ups (suggestions, not started)

- Create temp files off the folder thread too: still one at a time, 1.0 s
  of b's 4.1 s busy in a first sync (D19). For example, `StdFs` could
  create the file inside `place_temps` and buffer a small file's bytes
  until then.
- Keep the stage timers of D19 as a switch (`SYNCMAX_PROFILE`): they were
  removed to keep the engine diff small, and the next performance task
  will want them again.
- Repeat scenario 1 on a quiet machine: an emulator and Gradle ran during
  the 2026-12-16 runs, and single runs varied by up to 2.6 s.

## CLI and daemon follow-ups (suggestions, not started)

- A control channel to a running daemon (a local socket or named pipe).
  Today `pair`, `scan` and `history` take the home lock, so the daemon must
  be stopped first, and there is no command to approve changes the
  mass-change guard holds (rule 5): `status` shows them, nothing lets them
  through. M4 did not need it, since the app hosts the daemon (D17); the
  CLI still does.
- Make the reconnect backoff cap a setting: 2 s suits the bench and a LAN,
  but a laptop away from home would dial every 2 s.
- `pair listen` needs a concrete listen IP in `config.json`; with
  `0.0.0.0` it cannot print an address to dial. Discovery on the LAN
  (iroh's mDNS lookup) would remove the need.

## M1: spikes

Each spike ends with a measured result written into DECISIONS.md. Spikes (b)
and (d) are done (D11, D13; see CHANGELOG); (c) has its local part done.
Spike (e) moved to M7 (D14). Neither (a) nor (c) blocks M2: M2 runs two
instances on one machine, and (c) matters from M3.

- [ ] (a) iroh: direct-connection rate between home Wi-Fi and mobile data,
      20 attempts; relay fallback works.
      **Waiting on the user** for: a second computer (any OS) that can join the
      phone's mobile hotspot, so one end sits behind the carrier's NAT; and an
      OK to use n0's free public relays for the test (our own Oracle relay
      needs an Oracle account, D10). Next step once given: build a small
      `spikes/iroh` dial-and-report binary for both machines.
- [ ] (c) OpenDAL: write and list packs on R2 (free tier), WebDAV, Google Drive
      and OneDrive. Note rate limits.
      **Waiting on the user** for test-only credentials, put in a gitignored
      `.env` (never pasted in chat): R2 bucket, access key id and secret
      (Cloudflare asks for a payment method to turn R2 on even on the free
      tier, A); a WebDAV account (Nextcloud, Koofr or a NAS); Google Drive and
      OneDrive OAuth apps (free, in Google Cloud console and Azure app
      registrations) with a refresh token each (item 5 lists them; one
      `.env` serves both). The local part is done (D12):
      `spikes/storage` passes against rclone's WebDAV and S3 servers, and runs
      against the real ones with only env vars changed (see its README).
## M7: Apple platforms (later, D14)

- [ ] Spike (e), moved from M1 (D14): iOS File Provider extension with the
      Rust core linked; peak memory, built on a GitHub macOS runner.
      **Built**: `spikes/ios_fileprovider` (Rust core with a C interface and a
      `memprobe` binary; XcodeGen spec for a host app and a replicated File
      Provider extension that calls the core) and the manual workflow
      `.github/workflows/ios-spike.yml`.
      **Verified** on Windows only: Rust tests, clippy and fmt, and clippy
      for `aarch64-apple-ios` and `aarch64-apple-ios-sim`
      (`scripts/ci_local.sh`). The Swift code, the Xcode build and the
      footprint test have not run yet.
      **Waiting on the user**: the Actions allowance. Job times in the
      private repos `readmax` and `startup` add up to about 3,500 weighted
      minutes since 2026-12-01 (A: from the jobs API, Windows at 2x; the
      billing API needs a `user` token scope that gh does not have). That is
      past the 2,000 free minutes of GitHub Free (A: docs, and a third-party
      report says the allowance became $12 of usage in October 2026). One
      run is about 8 macOS minutes, 80 weighted (A), capped at 15 (150).
      Since 2026-12-17 syncmax is public, where standard runners cost no
      minutes (A: GitHub's billing docs, not checked against a real run).
      The user still decides whether to start one. Next step once the user OKs a run: `gh workflow run ios-spike.yml`,
      fix what fails, write `lab/results/` and a decision entry.
      Change from the brief: the job pins `macos-26`, which is what
      `macos-latest` points to today (V, runner-images README), so a later
      image change does not alter the numbers.

## Open design questions

- None open. The GC lease question (from D12) is settled by D18: GC is
  safe without a lock, and the lease only saves work. The simulator test
  comes before the GC code (M3 steps 5 and 6).

## Chunker follow-ups (suggestions, not started)

- Trim the worst-case edit cost at 32 KiB (196 KB, near the 200 KB target):
  try FastCDC normalization level 2 and max = 2 x avg in `spikes/chunker`.
- Seed the FastCDC gear table from the folder key (`with_level_and_seed`), so
  chunk boundaries cannot fingerprint a known file. Measure the speed cost.
- Measure chunk-and-hash speed on a real Android phone: run the
  `spikes/frb_hello` test on it (needs the phone from item 1, USB debugging
  on). The emulator result (1,322 MiB/s) runs on the desktop CPU.

## UI follow-ups (suggestions, not started)

- **Look at the restyled app on real screens** (D21). The screenshots
  come from widget tests with static Segoe UI standing in for Segoe UI
  Variable. Unknown: whether Flutter on Windows finds the family name
  `Segoe UI Variable Text` (it falls back to Segoe UI if not), and how
  Android's status and navigation bars look in dark mode.
- A light, dark or system switch in the app, as Readmax and NoteMax have
  (changes behavior: needs the user's OK).
- When Syncmax grows a second section, take the family's sidebar (PC)
  and drawer (phone) from DESIGN.md, Navigation pattern.
- Readmax buttons shrink to 97% when pressed; Flutter's do not. Small;
  only if the difference shows.
- Move `theme.dart`, `line_icon.dart` and the tokens into a shared
  package if a second Flutter sibling appears.
- Check what D4's "would change if" names and D13 did not cover: a system
  tray icon on Windows (and macOS, Linux) and a long-running background
  service on Android, both from a Flutter app with the Rust core.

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
