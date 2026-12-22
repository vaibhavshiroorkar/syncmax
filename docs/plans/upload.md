# Upload: add files to a synced folder from the app

The user asked for upload in the app (2026-12-22): "I need user
capabilities like upload and files." The files list exists (D24). This
plan adds the way in. It narrows one non-goal in
[syncmax-plan.md](syncmax-plan.md): the app still is not a file manager
(no rename, move or delete), but it can add files.

Labels: V verified (how), A assumed, U unknown.

## What the user gets

1. **Add files** on a folder's Files page, PC and phone: pick one or
   more files; Syncmax copies them into the folder you are looking at,
   and they sync from there.
2. **Share to Syncmax** on Android: in the gallery or any app, share
   photos or files to Syncmax, pick a folder, and they are copied in.

## Rules

- A copy never replaces a file. A taken name gets a number before the
  extension: `photo.jpg`, then `photo (2).jpg`.
- Each copy is written to the folder's temp area (`.syncmax/tmp`), made
  durable, then renamed into place with a no-replace rename, the same
  path a synced file takes (`Fs::create_temp`, `rename_noreplace`). A
  crash leaves at most a temp file, which the engine clears at start.
- The copy runs on the folder's own thread (`App::with_engine`), so it
  cannot race a scan or a sync, then scans so the files go out at once.
- A missing folder (rule 6) refuses the copy.
- The source file is only read, never moved or deleted.

## Steps

- [x] 1. Rust: `App::add_files` with the rules above, tests first
      (`crates/app/tests/upload.rs`). Bridge: paths on a PC, file
      descriptors from Android's picker.
- [x] 2. Files page: Add files button. PC: the system file picker.
      Android: `ACTION_OPEN_DOCUMENT` with several files.
- [x] 3. Android share target: `ACTION_SEND` and `ACTION_SEND_MULTIPLE`
      open a "Save to Syncmax" page that picks the folder.
- [x] 4. Release after step 2 and again after step 3 (0.2.4, 0.2.5).

## Design notes for step 1 (read from the code, 2026-12-22)

- Put it in `crates/app/src/upload.rs`, using `with_engine`, `e.fs()`
  (`create_temp`, `write_at` in 1 MiB pieces, `sync`, then
  `rename_noreplace` in a loop over candidate names, then `set_mtime` to
  the source's mtime) and `e.scan(now)`. On a failure, remove the temp
  with `remove_owned`.
- Rule 6: check `e.fs().marker_matches(&e.config().folder.to_string())`
  first; `marker_ok` is private.
- Names: replace characters `check_windows` refuses with `_`, trim a
  trailing dot or space, then require `check_safe` and `check_windows`
  (`crates/fs/src/names.rs`) so the file can reach a Windows PC.
- Receive only: refuse, "files added here would not be sent".
- Report which added files match the folder's ignore patterns.
- Sources: on a PC, paths from `file_selector` (already a dependency);
  on Android, Kotlin opens the picked or shared URIs and hands Rust
  `{name, fd}` pairs (`detachFd`), as `SafBridge.open` does.

## Built so far

- Steps 1 and 2 (D34, 2026-12-22), released in 0.2.4.
- Step 3 (D35, 2026-12-22), released in 0.2.5.

## Known limits (A)

- A large file blocks its folder's sync while it copies.
- Files shared as text (not a file) are left for quick send (0.4).
