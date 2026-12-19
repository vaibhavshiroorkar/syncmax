# History and conflicts in the app (Preview 1, 0.3)

Preview 1 promises a history view and a conflicts view
([syncmax-plan.md](syncmax-plan.md), "Releases and features"). The engine
already keeps both; the app shows neither. This plan adds the two screens,
Windows first, with the phone layout from the same code.

Labels: V verified (how), A assumed, U unknown.

## What exists (V, read in the code on 2026-12-19)

- **History**: every replaced or deleted file moves to
  `.syncmax/history/` and gets a row in the index's `history` table (path,
  size, mtime, version, origin, stored path, time, reason). `Engine::history`
  lists rows; `Engine::restore` moves one back to its old path if that is
  free, else next to it as `x 2.txt`, and leaves the next scan to record it
  (`crates/engine/src/history.rs`). The CLI's `history list` and
  `history restore` call these with the daemon stopped.
- **Conflicts** (rule 4): the losing side of two concurrent edits becomes
  an ordinary file `x (conflict, <device>, <yyyy-mm-dd hhmm>).ext` next to
  the winner, made by `decide::conflict_name` and synced like any file. There
  is no conflict table; a conflict is open while its copy exists.
- **The app** hosts the daemon in-process (D17). Each folder's engine is
  owned by one thread that takes events from a channel
  (`crates/daemon/src/folder.rs`).

## Choices

1. **Calls reach the engine on its own thread.** A new event,
   `Ev::Call(closure)`, runs a closure on the folder thread between polls
   and sends the result back. The daemon publishes its folder senders in a
   map the app holds (`FolderCalls`). With the daemon stopped, the app opens
   the engine itself while holding the daemon slot, so the daemon cannot
   start under it. Stopping the daemon for each call (as the CLI does) would
   drop every link for a read.
2. **Restore in the app replaces the current file.** The current file goes
   to history first, then the old version moves into the path, the way
   Dropbox and OneDrive restore (A: their help pages; not re-checked). The
   CLI keeps its "next to it" restore. Both obey rule 2: nothing is replaced
   without going to history.
3. **Open conflicts are found by name.** The engine lists live index
   entries whose name parses as a conflict copy and pairs each with the file
   at its original path. No schema change. A user file whose name happens to
   match the pattern shows up too (A: rare; it can be resolved like any).
4. **Resolving a conflict, three ways** (ARCHITECTURE rule 4: keep mine,
   keep theirs, keep both):
   - **Keep the file at the path**: the copy moves to history; the copy's
     path gets a tombstone.
   - **Keep the copy**: the file at the path moves to history; the copy
     moves into the path; the path gets a new version on top of the old
     one, and the copy's path a tombstone.
   - **Keep both**: the copy is renamed to the first free `x 2.ext`,
     `x 3.ext`, ...
   Every step moves files with `rename_noreplace`; nothing is deleted or
   written in place (rule 1). Other devices receive ordinary new versions
   and tombstones, so their replaced files go to their history too.
5. **The engine records these changes itself**, in one index transaction
   after the file moves, instead of leaving them to the next scan: the
   scanner compares size and mtime, and a copy moved over a file of the
   same size and mtime would go unseen. Each call returns the entries it
   recorded (as a `ScanReport`), which the simulator counts as user actions.
6. **Refuse, do not guess**: a call is refused with a message when the
   folder is stopped (rule 6), a file is being fetched at either path, or
   the disk no longer matches the index (a change the scanner has not seen
   yet; the call asks for a rescan). The user tries again a moment later.
7. **Conflict count on the home screen**: the folder thread counts open
   conflicts when the index changed since the last count and writes it into
   the status file; the folder card shows "Conflicts 2".

## Never-lose-data check (rules 1 and 2)

These are new engine writes, so simulator tests come first
(`sim/tests/rules.rs`):

- Restore over a live file: the replaced file is in history, every device
  converges on the restored bytes, invariants hold.
- Restore over a path that is now deleted.
- Each of the three resolutions after a rule 4 conflict: devices converge,
  the dropped side is in history on every device, invariants hold.
- Refusal when the disk changed under the index: nothing moves.
- Random seeds with the new user actions mixed in (`Params::app_ops`, off
  by default so the recorded regression seeds replay unchanged;
  `--app-ops` on the simulator command).

## Bridge calls (`app/rust/src/api/app.rs`)

| Call | Returns |
|---|---|
| `history(folder_id)` | `Vec<VersionInfo>`: id, path, size, modified, stored, reason, device |
| `restore(folder_id, id)` | the path restored |
| `conflicts(folder_id)` | `Vec<ConflictInfo>`: path, copy path, the copy and the current file (device, size, modified) |
| `resolve(folder_id, copy_path, keep)` | a sentence for the snack bar |

`FolderInfo` gains `conflicts: u32`.

## Screens (`app/lib/src/ui/`)

- **Folder card** (home): two outlined buttons, "History" and
  "Conflicts" (with the count when there are any).
- **History page**: a filter field, then one card per file path, newest
  first, each version a line (why it was kept, when, size, from which
  device) with a "Restore" button. Restore asks once ("the current file
  is kept in history") and shows a snack bar. Empty: one sentence.
- **Conflicts page**: one sentence on what a conflict is, then one card
  per conflict: the file at the path and the copy, each with "Keep this",
  and "Keep both" under them. Empty: one sentence.

Family look from `theme.dart` (D21), no S logo inside the app. Widget tests
in `app/test/screens_test.dart`: both pages, with and without entries,
light and dark, phone and PC.

## Steps (also in PENDING)

1. Plan (this file).
2. Simulator tests for restore and the three resolutions (fail first).
3. Engine: `restore_over`, `conflicts`, `resolve`, conflict-name parser,
   refusal error. Simulator tests pass; random seeds with `--app-ops`.
4. Daemon: `Ev::Call`, `FolderCalls`, conflict count in the status file.
5. `syncmax-app` and the bridge calls; regenerate the bindings.
6. Screens and widget tests; screenshots drawn.
7. Docs (CHANGELOG, PENDING, HANDBOOK, DECISIONS D23); `ci_local.sh`.

## Not in this step

- A text diff or three-way merge of the two sides (ARCHITECTURE rule 4
  mentions one; history holds the ancestor). Later.
- History size against the disk budget (rule 2), and pruning from the app.
- A notice when an edit beat a delete (rule 3).
