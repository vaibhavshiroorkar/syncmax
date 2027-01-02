//! Sync direction is local to this index. Switching modes and releasing
//! private edits commit together so a restart cannot split them (D27).

use syncmax_fs::Fs;
use syncmax_index::{Delta, FileRow};
use syncmax_types::{ChunkRef, Entry, Mtime, marked_dir};

use crate::{Direction, Engine, Error, Result, ScanReport};

impl<F: Fs> Engine<F> {
    pub fn direction(&self) -> Direction {
        self.direction
    }

    pub(crate) fn receiving_only(&self) -> bool {
        matches!(self.direction, Direction::ReceiveOnly { .. })
    }

    /// Scans, restores and conflict resolutions use the same publication
    /// rule. A private edit retains its base vector across repeated edits.
    pub(crate) fn record_local(
        &self,
        e: &mut Entry,
        prior: Option<&FileRow>,
        delta: Option<&Delta>,
        chunks: &[ChunkRef],
    ) -> syncmax_index::Result<()> {
        let ix = &self.ix;
        ix.unhold_need(&e.path)?;
        if !self.receiving_only() {
            ix.put_file(e, None, delta, chunks)?;
            return Ok(());
        }
        e.version = prior.map(|r| r.entry.version.clone()).unwrap_or_default();
        if let Some(old) = prior.filter(|r| !r.private) {
            let list = ix.file_chunks(old.id)?;
            ix.put_private(e, None, chunks, Some((&old.entry, old.source, &list)))?;
        } else {
            ix.put_private(e, None, chunks, None)?;
        }
        // A user who undoes their own change has nothing left to send.
        match ix.get_base(&e.path)? {
            Some(b) if b.entry.same_content(e) => {
                let mut shared = b.entry;
                shared.mtime = e.mtime;
                ix.put_file(&shared, b.source, None, chunks)?;
            }
            None if e.deleted => ix.remove_file(&e.path)?,
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn local_report(&self, entries: Vec<Entry>) -> ScanReport {
        if self.receiving_only() {
            ScanReport {
                kept_here: entries,
                ..ScanReport::default()
            }
        } else {
            ScanReport {
                changed: entries,
                ..ScanReport::default()
            }
        }
    }

    pub fn set_direction(&mut self, mode: Direction, now: Mtime) -> Result<ScanReport> {
        let mut report = ScanReport::default();
        if mode == self.direction {
            return Ok(report);
        }
        // Capture unscanned edits under the old rule before sharing again.
        let release = self.receiving_only() && !matches!(mode, Direction::ReceiveOnly { .. });
        if release {
            report = self.scan(now)?;
            if report.stopped {
                return Err(Error::Refused("The folder is stopped.".into()));
            }
            report.kept_here.clear();
        }
        for path in self.fetch.jobs.keys().cloned().collect::<Vec<_>>() {
            self.abort_job(&path)?;
        }
        self.ix.tx(|ix| -> Result<()> {
            if release {
                report.changed = self.release_private(&self.ignores)?;
            }
            ix.clear_held()?;
            ix.set_direction(mode)?;
            Ok(())
        })?;
        self.direction = mode;
        self.guard_waiting = None;
        self.guard_approved = 0;
        self.fetch.stalled.clear();
        Ok(report)
    }

    /// Override only versions we have seen. An edit made after the
    /// confirmation can still conflict with this one.
    pub fn push_mine(&mut self, now: Mtime) -> Result<ScanReport> {
        if self.direction != Direction::SendOnly {
            return Err(Error::Refused("This folder must be send only.".into()));
        }
        let mut report = self.scan(now)?;
        if report.stopped {
            return Err(Error::Refused("The folder is stopped.".into()));
        }
        self.ix.tx(|ix| -> Result<()> {
            for n in ix.needs(i64::MAX as usize)? {
                // An ignored path is left as it is on every device (D28).
                if self.ignores.is_ignored(&n.entry.path) {
                    continue;
                }
                let (mut e, list) = match ix.get_file(&n.entry.path)? {
                    // Removed from this device (D47): no bytes to push.
                    Some(r) if !r.entry.deleted && !r.here() => continue,
                    Some(r) => {
                        let mut e = r.entry;
                        e.version = e.version.merged(&n.entry.version).bumped(self.cfg.device);
                        (e, ix.file_chunks(r.id)?)
                    }
                    None => (self.tombstone(&n.entry, now), Vec::new()),
                };
                e.origin = self.cfg.device;
                ix.put_file(&e, None, None, &list)?;
                ix.remove_need(&e.path)?;
                report.changed.push(e);
            }
            Ok(())
        })?;
        Ok(report)
    }

    /// A private addition has no shared bytes to fetch. For edits and
    /// deletes, queue the saved base unless a newer version is pending.
    /// The normal executor verifies the replacement before stashing ours.
    pub fn undo_local(&mut self, now: Mtime) -> Result<ScanReport> {
        if !self.receiving_only() {
            return Err(Error::Refused("This folder must be receive only.".into()));
        }
        if self.scan(now)?.stopped {
            return Err(Error::Refused("The folder is stopped.".into()));
        }
        for row in self.ix.private_rows()? {
            let path = &row.entry.path;
            // The engine leaves ignored files alone, Undo too (D28).
            if self.ignores.is_ignored(path) {
                continue;
            }
            if let Some(need) = self.ix.get_need(path)? {
                // A confirmed Undo includes private edits to files deleted
                // elsewhere. Automatic sync still keeps those files.
                if need.entry.deleted
                    && !row.entry.deleted
                    && need.entry.version.dominates_or_equals(&row.entry.version)
                {
                    self.ready_for_user(&[path])?;
                    self.apply_delete(&need, Some(&row), &need.entry, now)?;
                }
                continue;
            }
            if let Some(base) = self.ix.get_base(path)? {
                let chunks = self.ix.base_chunks(base.id)?;
                let peer = base.source.unwrap_or(self.cfg.device);
                self.ix
                    .tx(|ix| ix.put_need(&peer, &base.entry, None, Some(&chunks)))?;
            } else if let Some(dir) = marked_dir(path) {
                self.remove_dir(dir)?;
                self.ix.tx(|ix| ix.remove_file(path))?;
            } else {
                self.ready_for_user(&[path])?;
                let list = self.ix.file_chunks(row.id)?;
                let stored = self.stash(path, now)?;
                self.ix.tx(|ix| -> Result<()> {
                    ix.add_history(&row.entry, &stored, &list, now, "undone")?;
                    ix.remove_file(path)?;
                    Ok(())
                })?;
                self.prune_dirs(path)?;
            }
        }
        Ok(ScanReport::default())
    }
}
