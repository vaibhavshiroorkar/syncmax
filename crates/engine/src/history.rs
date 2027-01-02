//! History: list, restore and prune versions kept under `.syncmax/history`.

use std::io;

use syncmax_fs::Fs;
use syncmax_index::{ActivityQuery, ActivityRow, HistoryRow};
use syncmax_types::{Mtime, numbered};

use crate::{BadMessage, Engine, Error, HistorySettings, MIN_KEEP, Result};

impl<F: Fs> Engine<F> {
    /// Kept versions, newest first; `path` filters to one original path.
    pub fn history(&self, path: Option<&str>) -> Result<Vec<HistoryRow>> {
        Ok(self.ix.history(path)?)
    }

    /// What happened to the folder's files, newest first (D60).
    pub fn activity(&self, q: &ActivityQuery) -> Result<Vec<ActivityRow>> {
        Ok(self.ix.activity(q)?)
    }

    /// Move a kept version back into the folder: to its old path if that is
    /// free, else next to it with a number. The next scan records it as a
    /// local change. Returns the path it went to.
    pub fn restore(&mut self, id: i64) -> Result<String> {
        let row = self
            .ix
            .history_by_id(id)?
            .ok_or_else(|| BadMessage(format!("no history version {id}")))?;
        let mut target = row.entry.path.clone();
        let mut n = 2;
        while self.fs.stat(&target)?.is_some() || self.fs.is_dir(&target)? {
            target = numbered(&row.entry.path, n, false);
            n += 1;
        }
        self.fs.rename_noreplace(&row.stored, &target)?;
        self.ix.tx(|ix| ix.remove_history(id))?;
        Ok(target)
    }

    pub fn history_settings(&self) -> HistorySettings {
        self.history
    }

    /// Change how much history this device keeps, then prune to it.
    /// Returns how many versions went.
    pub fn set_history_settings(&mut self, s: HistorySettings, now: Mtime) -> Result<usize> {
        if s.keep_days == Some(0) {
            return Err(Error::Refused("Keep history for at least one day.".into()));
        }
        if s.max_bytes == Some(0) {
            return Err(Error::Refused("A size limit must be above zero.".into()));
        }
        self.ix.set_history_settings(&s)?;
        self.history = s;
        self.prune_history(now)
    }

    /// Remove versions past the kept days, then the oldest ones while
    /// history is over the size limit, sparing any kept under [`MIN_KEEP`].
    /// Returns how many went. Old rows of the log go too (D60). Prunes
    /// nothing while the folder or its marker is missing (rule 6): its
    /// versions cannot be seen then.
    pub fn prune_history(&mut self, now: Mtime) -> Result<usize> {
        if !self.marker_ok()? {
            return Ok(0);
        }
        self.ix.prune_activity()?;
        let mut gone = 0;
        if let Some(days) = self.history.keep_days {
            let cutoff = now.saturating_sub(MIN_KEEP.saturating_mul(Mtime::from(days)));
            for row in self.ix.history_before(cutoff)? {
                self.drop_version(&row)?;
                gone += 1;
            }
        }
        if let Some(max) = self.history.max_bytes {
            let mut total = self.ix.history_bytes()?;
            for row in self.ix.history_before(now.saturating_sub(MIN_KEEP))? {
                if total <= max {
                    break;
                }
                self.drop_version(&row)?;
                total = total.saturating_sub(row.entry.size);
                gone += 1;
            }
        }
        Ok(gone)
    }

    /// Remove every kept version ("Empty history"). Returns how many.
    pub fn empty_history(&mut self) -> Result<usize> {
        if !self.marker_ok()? {
            return Err(Error::Refused(
                "The folder is missing; connect it, then empty its history.".into(),
            ));
        }
        let all = self.ix.history_before(Mtime::MAX)?;
        for row in &all {
            self.drop_version(row)?;
        }
        Ok(all.len())
    }

    /// The row goes first: a crash between the two steps leaves a stored
    /// file nothing lists (wasted space), never a listed version that
    /// cannot be restored.
    fn drop_version(&mut self, row: &HistoryRow) -> Result<()> {
        self.ix.tx(|ix| ix.remove_history(row.id))?;
        match self.fs.remove_owned(&row.stored) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}
