//! Empty folders sync (D57).
//!
//! In the index a folder made for its own sake is the entry of a file of
//! zero bytes, [`dir_mark`], and "the bytes are here" means that the
//! folder exists. So versions, deletes, ignores, directions and removal
//! from one device go by the rules for files, and two devices that make
//! the same folder never conflict. No such file is written here.
//!
//! The scan records a folder that holds no file. The entry then stays
//! while files come and go, and the folder outlasts its last file. A
//! folder with files and no entry goes with its last file, as before.

use syncmax_fs::Fs;
use syncmax_index::{FileRow, NeedRow, Presence};
use syncmax_types::{Entry, Mtime, dir_mark, marked_dir};

use crate::remove::leave_first;
use crate::scan::empty_list_hash;
use crate::{Engine, Result};

const FOLDER_HERE: &str = "a folder here has the name of this file";

impl<F: Fs> Engine<F> {
    /// Record each of `dirs`, which are on the disk, as a local change.
    pub(crate) fn record_dirs(&self, dirs: &[String], now: Mtime) -> Result<Vec<Entry>> {
        let mut entries = Vec::with_capacity(dirs.len());
        self.ix.tx(|ix| -> Result<()> {
            for dir in dirs {
                let path = dir_mark(dir);
                let prior = ix.get_file(&path)?;
                let version = prior.as_ref().map(|p| p.entry.version.clone());
                let mut e = Entry {
                    path,
                    size: 0,
                    mtime: now,
                    version: version.unwrap_or_default().bumped(self.cfg.device),
                    deleted: false,
                    origin: self.cfg.device,
                    list_hash: empty_list_hash(),
                    chunk_count: 0,
                };
                self.record_local(&mut e, prior.as_ref(), None, &[])?;
                ix.set_presence(&e.path, Presence::Here)?;
                entries.push(e);
            }
            Ok(())
        })?;
        Ok(entries)
    }

    /// Make the folder a need stands for. There is nothing to fetch.
    pub(crate) fn apply_dir(&mut self, need: &NeedRow, e: &Entry) -> Result<()> {
        let path = &need.entry.path;
        let dir = marked_dir(path).expect("a folder's entry");
        if let Err(err) = self.fs.make_dir(dir)
            // Looking below a file is an error on some systems.
            && !matches!(self.fs.is_dir(dir), Ok(true))
        {
            return match self.file_at_or_above(dir)? {
                Some(file) => self.file_in_the_way(path, &file),
                None => Err(err.into()),
            };
        }
        self.ix.tx(|ix| -> Result<()> {
            ix.put_file(e, Self::source_for(need, e), need.delta.as_ref(), &[])?;
            ix.set_presence(path, Presence::Here)?;
            ix.remove_need(path)?;
            Ok(())
        })
    }

    /// The file on the disk that has the place of `dir`, or of a directory
    /// it is in.
    fn file_at_or_above(&self, dir: &str) -> Result<Option<String>> {
        let ends = dir.match_indices('/').map(|(i, _)| i).chain([dir.len()]);
        for end in ends {
            if self.fs.stat(&dir[..end])?.is_some() {
                return Ok(Some(dir[..end].to_string()));
            }
        }
        Ok(None)
    }

    /// A file that is not to be shared, or that no scan saw yet.
    fn file_in_the_way(&mut self, path: &str, file: &str) -> Result<()> {
        let known = self.ix.get_file(file)?.is_some_and(|r| r.here());
        if known || self.ignores.is_ignored(file) {
            self.block(path, &format!("a file named {file} is here"));
        } else {
            self.rescan = true;
        }
        Ok(())
    }

    /// Whether a file shared by the devices has the name of `dir`, or of a
    /// directory it is in. The file has bytes to lose and the folder has
    /// none, so the folder's entry goes. Every device that knows the file
    /// says so: if some brought the folder back, the devices would answer
    /// each other for ever (seed 20190).
    pub(crate) fn no_room(&self, dir: &str) -> Result<bool> {
        if self.receiving_only() {
            return Ok(false);
        }
        let ends = dir.match_indices('/').map(|(i, _)| i).chain([dir.len()]);
        for end in ends {
            let file = &dir[..end];
            let live = match self.ix.get_need(file)? {
                Some(need) => !need.entry.deleted,
                None => {
                    let row = self.ix.get_file(file)?;
                    row.is_some_and(|r| !r.entry.deleted && !r.private)
                }
            };
            if live {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// End the folder a need is about, on every device.
    pub(crate) fn end_dir(
        &mut self,
        need: &NeedRow,
        local: Option<&FileRow>,
        now: Mtime,
    ) -> Result<()> {
        let path = &need.entry.path;
        if local.is_some_and(FileRow::here) {
            self.remove_dir(marked_dir(path).expect("a folder's entry"))?;
        }
        let mut last = need.entry.clone();
        if let Some(row) = local {
            last.version = last.version.merged(&row.entry.version);
        }
        let gone = self.tombstone(&last, now);
        self.ix.tx(|ix| -> Result<()> {
            ix.put_file(&gone, None, None, &[])?;
            ix.remove_need(path)?;
            Ok(())
        })
    }

    /// Whether a folder is at `path` that is to stay, with nothing but
    /// folders in it: it gives way to a file.
    pub(crate) fn gives_way(&self, path: &str) -> Result<bool> {
        Ok(self.dir_kept(path)? && !self.ix.any_file_in(path, false)?)
    }

    /// A file is to come where a folder without files is: the folder goes.
    pub(crate) fn give_way(&mut self, dir: &str, now: Mtime) -> Result<()> {
        let mut rows = self.ix.live_at_or_under(dir)?;
        // The file itself may be one that was removed from this device.
        rows.retain(|r| marked_dir(&r.entry.path).is_some());
        leave_first(&mut rows, |r| &r.entry.path);
        for row in rows {
            let inner = marked_dir(&row.entry.path).expect("a folder's entry");
            self.remove_dir(inner)?;
            if self.fs.is_dir(inner)? {
                // A file the index does not know is in it, or it is in use.
                self.block(dir, FOLDER_HERE);
                return Ok(());
            }
            let mut gone = self.tombstone(&row.entry, now);
            self.ix
                .tx(|_| self.record_local(&mut gone, Some(&row), None, &[]))?;
        }
        Ok(())
    }

    /// The place of a file from another device was taken just now: keep
    /// what is there, and let a scan find it, unless it is a folder that
    /// the index knows.
    pub(crate) fn path_taken(&mut self, path: &str) -> Result<()> {
        if self.fs.is_dir(path)? && self.ix.any_file_in(path, false)? {
            self.block(path, FOLDER_HERE);
        } else {
            self.rescan = true;
        }
        Ok(())
    }

    /// Something here is in the way of the need at `path`. Trying again
    /// makes sense only once something here changed.
    fn block(&mut self, path: &str, why: &str) {
        let shown = marked_dir(path).unwrap_or(path);
        self.held.insert(shown.to_string(), why.into());
        self.blocked.insert(path.to_string());
    }

    /// The index is at `seq` now: if that is new, try what was blocked.
    pub(crate) fn unblock(&mut self, seq: u64) {
        if self.blocked_at != seq {
            self.blocked_at = seq;
            for path in std::mem::take(&mut self.blocked) {
                self.held.remove(marked_dir(&path).unwrap_or(&path));
            }
        }
    }

    /// Whether the folder at `dir` is to stay without a file in it.
    pub(crate) fn dir_kept(&self, dir: &str) -> Result<bool> {
        let row = self.ix.get_file(&dir_mark(dir))?;
        Ok(row.as_ref().is_some_and(FileRow::here))
    }

    /// Remove `dir` if nothing is in it; true if it went. One that is in
    /// use stays for now: the next scan tries again, and does not take it
    /// for a folder the user made.
    fn drop_dir(&mut self, dir: &str) -> bool {
        self.fs.remove_empty_dir(dir).unwrap_or_else(|e| {
            syncmax_types::log!("could not remove an empty directory", "{dir}: {e}");
            self.undropped.insert(dir.to_string());
            false
        })
    }

    /// Remove the directories `path` is in from the innermost up, until
    /// one holds something or is to stay. Without the second, the next
    /// scan would take a folder removed here for one the user deleted.
    pub(crate) fn prune_dirs(&mut self, path: &str) -> Result<()> {
        let mut rel = path;
        while let Some((parent, _)) = rel.rsplit_once('/') {
            if self.dir_kept(parent)? || !self.drop_dir(parent) {
                break;
            }
            rel = parent;
        }
        Ok(())
    }

    /// Remove a folder whose entry goes. With a file in it, it stays: that
    /// file's own delete takes it along, if there is one.
    pub(crate) fn remove_dir(&mut self, dir: &str) -> Result<()> {
        let file = dir_mark(dir);
        if self.fs.stat(&file)?.is_some_and(|m| m.size == 0) {
            self.drop_mark_file(&file);
        }
        if self.drop_dir(dir) {
            self.prune_dirs(dir)?;
        }
        Ok(())
    }

    /// A version before 0.2.25 wrote the entry as a file of zero bytes.
    pub(crate) fn drop_mark_file(&self, path: &str) {
        let gone = self
            .move_to_temp(path)
            .and_then(|temp| self.fs.remove_owned(&temp));
        if let Err(e) = gone {
            syncmax_types::log!("could not remove a folder's old file", "{path}: {e}");
        }
    }

    /// Try again to remove the directories that were in use.
    pub(crate) fn retry_undropped(&mut self) -> Result<()> {
        for dir in std::mem::take(&mut self.undropped) {
            if !self.dir_kept(&dir)? && self.drop_dir(&dir) {
                self.prune_dirs(&dir)?;
            }
        }
        Ok(())
    }

    /// Whether `dir` only still exists because it, or a directory in it,
    /// was in use when it was to go.
    pub(crate) fn lingers(&self, dir: &str) -> bool {
        self.undropped.iter().any(|d| {
            d.strip_prefix(dir)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }
}
