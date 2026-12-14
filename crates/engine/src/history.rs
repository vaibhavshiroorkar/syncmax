//! History: list, restore and prune versions kept under `.syncmax/history`.

use std::io;

use syncmax_fs::Fs;
use syncmax_index::HistoryRow;
use syncmax_types::Mtime;

use crate::{BadMessage, Engine, Result};

impl<F: Fs> Engine<F> {
    /// Kept versions, newest first; `path` filters to one original path.
    pub fn history(&self, path: Option<&str>) -> Result<Vec<HistoryRow>> {
        Ok(self.ix.history(path)?)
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
        while self.fs.stat(&target)?.is_some() {
            target = crate::apply::numbered(&row.entry.path, n);
            n += 1;
        }
        self.fs.rename_noreplace(&row.stored, &target)?;
        self.ix.tx(|ix| ix.remove_history(id))?;
        Ok(target)
    }

    /// Delete versions older than the retention period. Returns how many.
    pub fn prune_history(&mut self, now: Mtime) -> Result<usize> {
        let old = self.ix.history_before(now - self.cfg.retention)?;
        for row in &old {
            match self.fs.remove_owned(&row.stored) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
            self.ix.tx(|ix| ix.remove_history(row.id))?;
        }
        Ok(old.len())
    }
}
