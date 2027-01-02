//! User actions from the app on top of sync: list and resolve conflicts,
//! and restore a kept version over the file at its path
//! (docs/plans/history-and-conflicts.md).
//!
//! Each action moves files only with `rename_noreplace`, sends what it
//! replaces to history first, and records the result in one index
//! transaction (rules 1 and 2). It does not wait for the next scan: the
//! scanner compares size and mtime, and a copy moved over a file of the
//! same size and mtime would go unseen. Each returns the entries it
//! recorded, as a scan does.

use std::io;

use syncmax_fs::Fs;
use syncmax_index::{FileRow, Index, Presence};
use syncmax_types::{ChunkRef, Entry, Mtime, numbered};

use crate::decide::parse_conflict_name;
use crate::scan::local_delta;
use crate::{Engine, Error, Result, ScanReport};

/// The history reason for a side the user dropped.
const RESOLVED: &str = "conflict resolved";

/// Which side of a conflict to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The file at the original path; the copy goes to history.
    Current,
    /// The conflict copy, moved into the path; the file there goes to
    /// history.
    Copy,
    /// Both: the copy gets a plain name next to the original.
    Both,
}

/// An open conflict: a conflict copy that still exists (rule 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The path both sides were edited at.
    pub path: String,
    /// The conflict copy: the side that lost the tie-break.
    pub copy: Entry,
    /// The device named in the copy's name.
    pub copy_device: String,
    /// What is at the path now; None if it was deleted since.
    pub current: Option<Entry>,
}

fn refused(why: impl Into<String>) -> Error {
    Error::Refused(why.into())
}

impl<F: Fs> Engine<F> {
    /// Open conflicts, by copy path.
    pub fn conflicts(&self) -> Result<Vec<Conflict>> {
        let mut out = Vec::new();
        // A copy removed from this device (D47) is settled elsewhere.
        for row in self.ix.conflict_copies()?.into_iter().filter(FileRow::here) {
            let Some((path, copy_device)) = parse_conflict_name(&row.entry.path) else {
                continue;
            };
            let current = self
                .ix
                .get_file(&path)?
                .map(|r| r.entry)
                .filter(|e| !e.deleted);
            out.push(Conflict {
                path,
                copy: row.entry,
                copy_device,
                current,
            });
        }
        Ok(out)
    }

    /// Resolve the conflict whose copy is at `copy_path`.
    pub fn resolve(&mut self, copy_path: &str, keep: Keep, now: Mtime) -> Result<ScanReport> {
        let (path, _) =
            parse_conflict_name(copy_path).ok_or_else(|| refused("not a conflict copy"))?;
        self.ready_for_user(&[copy_path, &path])?;
        let copy = self
            .ix
            .get_file(copy_path)?
            .filter(FileRow::here)
            .ok_or_else(|| refused("the conflict copy is gone"))?;
        let chunks = self.ix.file_chunks(copy.id)?;
        let changed = match keep {
            Keep::Current => {
                let stored = self.stash(copy_path, now)?;
                self.prune_dirs(copy_path)?;
                let mut gone = self.tombstone(&copy.entry, now);
                self.ix.tx(|ix| -> Result<()> {
                    ix.add_history(&copy.entry, &stored, &chunks, now, RESOLVED)?;
                    self.record_local(&mut gone, Some(&copy), None, &[])?;
                    Ok(())
                })?;
                vec![gone]
            }
            Keep::Copy | Keep::Both => {
                let to = match keep {
                    Keep::Copy => path,
                    _ => self.free_plain_path(&path)?,
                };
                let mut gone = self.tombstone(&copy.entry, now);
                let moved = self.move_from(
                    copy_path,
                    copy.entry.list_hash,
                    &chunks,
                    &to,
                    now,
                    RESOLVED,
                    |_| self.record_local(&mut gone, Some(&copy), None, &[]),
                )?;
                vec![moved, gone]
            }
        };
        Ok(self.local_report(changed))
    }

    /// Put kept version `id` back at its path. A live file there goes to
    /// history first, so the restore can itself be undone.
    pub fn restore_over(&mut self, id: i64, now: Mtime) -> Result<ScanReport> {
        let row = self
            .ix
            .history_by_id(id)?
            .ok_or_else(|| refused(format!("no kept version {id}")))?;
        let path = row.entry.path.clone();
        self.ready_for_user(&[&path])?;
        if self.fs.stat(&row.stored)?.is_none() {
            // Moved out by a restore that crashed before its commit; the
            // next scan recorded the file wherever it went.
            self.ix.tx(|ix| ix.remove_history(id))?;
            return Err(refused("this version is no longer kept"));
        }
        let chunks = self.ix.history_chunks(id)?;
        let logged = self.ix.last_activity()?;
        let restored = self.move_from(
            &row.stored,
            row.entry.list_hash,
            &chunks,
            &path,
            now,
            "replaced",
            |ix| ix.remove_history(id),
        )?;
        self.ix.log_restored(&restored.path, logged)?;
        Ok(self.local_report(vec![restored]))
    }

    /// Refuse a user action the engine cannot do safely right now: the
    /// folder is stopped (rule 6), a file is being fetched at one of the
    /// paths, or the disk changed under the index (the scanner has not
    /// recorded it yet, so the change could be filed under the wrong
    /// version). The user tries again a moment later.
    pub(crate) fn ready_for_user(&mut self, paths: &[&str]) -> Result<()> {
        if !self.marker_ok()? {
            return Err(refused("the folder is stopped"));
        }
        for p in paths {
            if self.ignores.is_ignored(p) {
                return Err(refused(format!(
                    "{p} is ignored on this device; change the ignore patterns first"
                )));
            }
            if self.fetch.jobs.contains_key(*p) {
                return Err(refused(format!("{p} is still syncing; try again shortly")));
            }
            let local = self.ix.get_file(p)?;
            if !self.disk_matches(p, local.as_ref())? {
                self.rescan = true;
                return Err(refused(format!(
                    "{p} changed since the last scan; try again shortly"
                )));
            }
        }
        Ok(())
    }

    /// Move the file at `from_path`, which holds `chunks`, to `to` and
    /// record it there as a new local version. A live file at `to` goes to
    /// history first, with reason `why`. `also` adds index writes to the
    /// same transaction.
    #[allow(clippy::too_many_arguments)]
    fn move_from(
        &self,
        from_path: &str,
        list_hash: [u8; 32],
        chunks: &[ChunkRef],
        to: &str,
        now: Mtime,
        why: &str,
        also: impl FnOnce(&Index) -> syncmax_index::Result<()>,
    ) -> Result<Entry> {
        let prior = self.ix.get_file(to)?;
        let live = prior.as_ref().filter(|p| !p.entry.deleted);
        if self.fs.is_dir(to)? {
            return Err(refused(format!("there is a folder named {to} now")));
        }
        let delta = local_delta(&self.ix, to, live, chunks, list_hash)?;
        let stashed = match live.filter(|l| l.here()) {
            Some(l) => Some((self.ix.file_chunks(l.id)?, self.stash(to, now)?)),
            None => None,
        };
        if let Err(e) = self.fs.rename_noreplace(from_path, to) {
            // Put the file that was at `to` back, so a failed move does not
            // leave the folder without it.
            if let Some((_, stored)) = &stashed
                && let Err(back) = self.fs.rename_noreplace(stored, to)
            {
                syncmax_types::log!(
                    "could not move a file back; it stays where it is",
                    "{stored} to {to}: {back}"
                );
            }
            return Err(e.into());
        }
        let meta = self.fs.stat(to)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{to} vanished as it moved"),
            )
        })?;
        let mut e = Entry {
            path: to.to_string(),
            size: meta.size,
            mtime: meta.mtime,
            version: prior
                .as_ref()
                .map(|p| p.entry.version.clone())
                .unwrap_or_default()
                .bumped(self.cfg.device),
            deleted: false,
            origin: self.cfg.device,
            list_hash,
            chunk_count: chunks.len() as u32,
        };
        self.ix.tx(|ix| -> Result<()> {
            if let (Some(l), Some((old, stored))) = (live, &stashed) {
                ix.add_history(&l.entry, stored, old, now, why)?;
            }
            self.record_local(&mut e, prior.as_ref(), delta.as_ref(), chunks)?;
            ix.set_presence(&e.path, Presence::Here)?;
            also(ix)?;
            Ok(())
        })?;
        Ok(e)
    }

    /// `x (2).ext`, `x (3).ext`, ...: the first that is free in the index and
    /// on disk.
    fn free_plain_path(&self, path: &str) -> Result<String> {
        for n in 2.. {
            let p = numbered(path, n, false);
            let taken = self.ix.get_file(&p)?.is_some_and(|r| !r.entry.deleted);
            if !taken && self.fs.stat(&p)?.is_none() && !self.fs.is_dir(&p)? {
                return Ok(p);
            }
        }
        unreachable!("plain names run out")
    }
}
