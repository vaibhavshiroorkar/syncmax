//! Rename and move from the app, and new directories (D52).
//!
//! To the other devices a move is a new file and a delete. If only the
//! delete reached them, the move would be a loss, so everything that could
//! stop the new file is looked for first: bytes that are not here, a name
//! that is ignored, taken or impossible on another device, a change the
//! scanner has not recorded. One such file refuses the whole request, and
//! nothing has moved yet.
//!
//! Then the disk changes, a directory in one step, and the index after it.
//! A crash in between leaves what a move in a file manager leaves, which
//! the next scan records.
//!
//! Sync knows files only. An empty directory is on this device until it
//! holds a file; the scan notes the ones it meets for the app's list.

use std::collections::btree_map::Entry as Slot;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io;

use syncmax_fs::{FileMeta, Fs, names};
use syncmax_index::{FileRow, Presence};
use syncmax_types::{Entry, Mtime};

use crate::scan::{BATCH, local_delta};
use crate::{Direction, Engine, Error, Result, ScanReport};

/// What [`Engine::move_items`] did.
#[derive(Debug, Default)]
pub struct Moved {
    pub report: ScanReport,
    /// Items that stayed where they were, each with why.
    pub failed: Vec<(String, String)>,
}

/// One checked move, and the files that go with it.
struct Plan {
    from: String,
    to: String,
    dir: bool,
    files: Vec<Going>,
}

struct Going {
    row: FileRow,
    /// The file as it was when its bytes were checked.
    meta: FileMeta,
    to: String,
}

fn refused(why: impl Into<String>) -> Error {
    Error::Refused(why.into())
}

/// (directory, name); the directory of a top-level item is "".
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn base(path: &str) -> &str {
    split(path).1
}

/// The directories `path` is in, from the top.
fn dirs_of(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(i, _)| &path[..i])
}

/// Whether `path` is `dir` or in it.
fn within(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// A name every device can store.
fn check_name(path: &str) -> Result<()> {
    names::check_safe(path)
        .and_then(|()| names::check_windows(path))
        .map_err(|p| refused(format!("This name cannot be used: {p}.")))
}

/// Why the disk refused, for the user.
fn disk_reason(e: &io::Error) -> String {
    const SHARING_VIOLATION: i32 = 32;
    if e.kind() == io::ErrorKind::PermissionDenied
        || (cfg!(windows) && e.raw_os_error() == Some(SHARING_VIOLATION))
    {
        "it may be open in another program; close it and try again".into()
    } else {
        e.to_string()
    }
}

/// The names in the directories a request writes to, in lower case: names
/// that differ in case only are one name on Windows and on phones.
#[derive(Default)]
struct Names(BTreeMap<String, HashSet<String>>);

impl<F: Fs> Engine<F> {
    /// Rename or move files and directories, each from one path to another.
    /// The directory it goes to must exist. Refused as a whole, with nothing
    /// changed, if any of them cannot go. Once they are on their way, an
    /// item the disk refuses stays, and the rest still move.
    pub fn move_items(&mut self, items: &[(String, String)], now: Mtime) -> Result<Moved> {
        self.may_arrange()?;
        let plans = self.plan_moves(items)?;
        let mut failed = Vec::new();
        let mut done = Vec::with_capacity(plans.len());
        for p in plans {
            let moved = if p.dir {
                self.fs.move_dir_noreplace(&p.from, &p.to)
            } else {
                self.fs.rename_noreplace(&p.from, &p.to)
            };
            if let Err(e) = moved {
                syncmax_types::log!("could not move an item", "{} to {}: {e}", p.from, p.to);
                // Whatever it left behind, the scan finds.
                self.rescan = true;
                failed.push((p.from, disk_reason(&e)));
                continue;
            }
            if p.dir {
                // Files no scan saw yet went along.
                self.rescan = true;
                self.rename_empty_dirs(&p.from, &p.to);
            }
            if !p.files.is_empty()
                && let Err(e) = self.fs.prune_empty_dirs(&p.from)
            {
                syncmax_types::log!("could not remove an empty directory", "{}: {e}", p.from);
            }
            done.push(p);
        }
        if done.is_empty()
            && let [(path, why)] = &failed[..]
        {
            return Err(refused(format!("{} did not move: {why}.", base(path))));
        }
        let files: Vec<Going> = done.into_iter().flat_map(|p| p.files).collect();
        let report = self.record_moves(files, now)?;
        Ok(Moved { report, failed })
    }

    /// Make an empty directory. It is on this device only until it holds a
    /// file.
    pub fn make_dir(&mut self, path: &str) -> Result<()> {
        self.may_arrange()?;
        check_name(path)?;
        self.check_free(path, None, &mut Names::default())?;
        self.not_ignored(path, true)?;
        self.fs.make_dir(path)?;
        self.empty_dirs.insert(path.to_string());
        Ok(())
    }

    /// The names of the directories in `dir` ("" for the top) that hold no
    /// file, not even an ignored one.
    pub fn empty_dirs(&self, dir: &str) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for path in self.empty_dirs.iter().filter(|p| split(p).0 == dir) {
            // Noted by the last scan; it may have gone since.
            if self.fs.is_dir(path)? {
                out.push(base(path).to_string());
            }
        }
        Ok(out)
    }

    /// Whether anything empty is at `path` or in it.
    pub(crate) fn holds_empty_dirs(&self, path: &str) -> bool {
        self.empty_dirs.iter().any(|d| within(d, path))
    }

    /// Remove the empty directories at `top` and in it, and then `top`
    /// itself if nothing is left.
    pub(crate) fn drop_empty_dirs(&mut self, top: &str) {
        let mut dirs = BTreeSet::new();
        for d in self.empty_dirs.iter().filter(|d| within(d, top)) {
            let all = dirs_of(d).chain([d.as_str()]);
            dirs.extend(all.filter(|p| within(p, top)));
        }
        let dirs: Vec<String> = dirs.into_iter().map(String::from).collect();
        // The inner ones sort after the ones they are in.
        for d in dirs.iter().rev() {
            match self.fs.remove_empty_dir(d) {
                Ok(true) => {
                    self.empty_dirs.remove(d);
                }
                Ok(false) => {}
                Err(e) => syncmax_types::log!("could not remove an empty directory", "{d}: {e}"),
            }
        }
    }

    fn rename_empty_dirs(&mut self, from: &str, to: &str) {
        self.empty_dirs = std::mem::take(&mut self.empty_dirs)
            .into_iter()
            .map(|d| {
                if within(&d, from) {
                    format!("{to}{}", &d[from.len()..])
                } else {
                    d
                }
            })
            .collect();
    }

    fn may_arrange(&mut self) -> Result<()> {
        if self.receiving_only() {
            return Err(refused(
                "This folder is Receive only on this device, so changes here would not \
                 reach your other devices. Change it in the folder's settings first.",
            ));
        }
        if !self.marker_ok()? {
            return Err(refused("the folder is stopped"));
        }
        Ok(())
    }

    fn plan_moves(&mut self, items: &[(String, String)]) -> Result<Vec<Plan>> {
        let mut names = Names::default();
        let mut plans = Vec::new();
        let going: HashSet<&str> = items.iter().map(|(from, _)| from.as_str()).collect();
        for (from, to) in items {
            // An item in a directory that moves goes with it.
            if dirs_of(from).any(|d| going.contains(d)) {
                continue;
            }
            check_name(to)?;
            if dirs_of(to).any(|d| going.contains(d)) {
                return Err(refused("A folder cannot move into itself."));
            }
            self.check_free(to, Some(from), &mut names)?;
            plans.push(self.plan_move(from, to)?);
        }
        Ok(plans)
    }

    fn plan_move(&mut self, from: &str, to: &str) -> Result<Plan> {
        let rows = self.ix.live_at_or_under(from)?;
        let dir = self.fs.is_dir(from)?;
        if rows.is_empty() && !dir {
            return Err(refused(format!(
                "{} is no longer in the folder.",
                base(from)
            )));
        }
        let applies = self.direction != Direction::SendOnly;
        if applies && self.ix.pending_at_or_under(from)? {
            return Err(refused(format!(
                "A change to {} from another device is not here yet. Try again once it is.",
                base(from)
            )));
        }
        if dir {
            self.not_ignored(to, true)?;
        }
        let mut files = Vec::with_capacity(rows.len());
        for row in rows {
            let to = format!("{to}{}", &row.entry.path[from.len()..]);
            let meta = self.check_file(&row, &to)?;
            files.push(Going { row, meta, to });
        }
        Ok(Plan {
            from: from.to_string(),
            to: to.to_string(),
            dir,
            files,
        })
    }

    /// Refuse a file whose new name would not reach the other devices.
    fn check_file(&mut self, row: &FileRow, to: &str) -> Result<FileMeta> {
        let path = &row.entry.path;
        let name = base(path);
        if !row.here() {
            return Err(refused(format!(
                "{name} is not on this device. Download it first."
            )));
        }
        if self.ignores.is_ignored(path) {
            return Err(refused(format!(
                "{name} is ignored on this device. Change the ignore patterns first."
            )));
        }
        check_name(to)?;
        self.not_ignored(to, false)?;
        if self.fetch.jobs.contains_key(path) {
            return Err(refused(format!(
                "{name} is still syncing. Try again shortly."
            )));
        }
        self.unchanged_on_disk(row)?.ok_or_else(|| {
            self.rescan = true;
            refused(format!("{name} changed just now. Try again shortly."))
        })
    }

    fn not_ignored(&self, path: &str, dir: bool) -> Result<()> {
        let hit = if dir {
            self.ignores.dir_ignored(path)
        } else {
            self.ignores.is_ignored(path)
        };
        if hit {
            return Err(refused(format!(
                "Files named {} are ignored on this device, so your other devices would \
                 not get it.",
                base(path)
            )));
        }
        Ok(())
    }

    /// Refuse `to` if its directory is not there, or its name is taken: on
    /// the disk, in the index (also by a file that is not on this device),
    /// by a file on its way here, or by an item before it in the request.
    fn check_free(&self, to: &str, from: Option<&str>, names: &mut Names) -> Result<()> {
        let (dir, name) = split(to);
        let known = dir.is_empty()
            || self.fs.is_dir(dir)?
            || !self.ix.list_dirs(dir, None, 1)?.is_empty()
            || !self.ix.list_files(dir)?.is_empty();
        if !known {
            return Err(refused(format!("The folder {dir} is no longer there.")));
        }
        let taken = match names.0.entry(dir.to_string()) {
            Slot::Occupied(o) => o.into_mut(),
            Slot::Vacant(v) => v.insert(self.names_in(dir)?),
        };
        let lower = name.to_lowercase();
        let own = from.is_some_and(|f| split(f).0 == dir && base(f).to_lowercase() == lower);
        if own && from != Some(to) {
            return Err(refused(
                "Only capital letters differ, and many devices do not tell such names \
                 apart. Use another name first.",
            ));
        }
        if !taken.insert(lower) || self.fs.stat(to)?.is_some() || self.fs.is_dir(to)? {
            return Err(refused(format!("There is already an item named {name}.")));
        }
        Ok(())
    }

    fn names_in(&self, dir: &str) -> Result<HashSet<String>> {
        let ix = &self.ix;
        let mut all = ix.list_dirs(dir, None, usize::MAX)?;
        all.extend(ix.list_files(dir)?.into_iter().map(|f| f.path));
        if self.direction != Direction::SendOnly {
            all.extend(ix.arriving_dirs(dir)?);
            all.extend(ix.arriving_files(dir)?.into_iter().map(|f| f.path));
        }
        all.extend(self.empty_dirs(dir)?);
        Ok(all.iter().map(|p| base(p).to_lowercase()).collect())
    }

    /// Record files that moved, each as a new version at its new path and a
    /// delete at the old one.
    fn record_moves(&mut self, files: Vec<Going>, now: Mtime) -> Result<ScanReport> {
        let mut entries = Vec::with_capacity(files.len() * 2);
        let mut recorded = Vec::with_capacity(files.len());
        for batch in files.chunks(BATCH) {
            let mut same = Vec::with_capacity(batch.len());
            for f in batch {
                // Written to as it moved: the scan reads it and sorts it out.
                match self.fs.stat(&f.to) {
                    Ok(Some(m)) if (m.size, m.mtime) == (f.meta.size, f.meta.mtime) => same.push(f),
                    _ => self.rescan = true,
                }
            }
            self.ix.tx(|ix| -> Result<()> {
                for f in &same {
                    let chunks = ix.file_chunks(f.row.id)?;
                    // Only a tombstone can be here: the name was free.
                    let prior = ix.get_file(&f.to)?;
                    let hash = f.row.entry.list_hash;
                    let delta = local_delta(ix, &f.to, None, &chunks, hash)?;
                    let mut e = Entry {
                        path: f.to.clone(),
                        mtime: f.meta.mtime,
                        version: prior
                            .as_ref()
                            .map(|p| p.entry.version.clone())
                            .unwrap_or_default()
                            .bumped(self.cfg.device),
                        origin: self.cfg.device,
                        ..f.row.entry.clone()
                    };
                    self.record_local(&mut e, prior.as_ref(), delta.as_ref(), &chunks)?;
                    ix.set_presence(&e.path, Presence::Here)?;
                    entries.push(e);
                }
                Ok(())
            })?;
            recorded.extend(same);
        }
        // The deletes last, as in a scan: the other devices then build the
        // new files from the old ones.
        for batch in recorded.chunks(BATCH) {
            self.ix.tx(|_| -> Result<()> {
                for f in batch {
                    let mut e = self.tombstone(&f.row.entry, now);
                    self.record_local(&mut e, Some(&f.row), None, &[])?;
                    entries.push(e);
                }
                Ok(())
            })?;
        }
        Ok(self.local_report(entries))
    }
}
