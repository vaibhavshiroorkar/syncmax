//! Entries the engine could not hand over. It answers "missing" for a
//! chunk when the file changed since its batch, but also when the read
//! failed, say while the disk was unplugged. Such an entry waits in the
//! cache and is asked for again each refresh round, until a version of
//! its path commits. The committed batch counter moves on regardless, so
//! nothing else waits behind it, and a restart keeps it.
//!
//! Only a job's last entry for a path counts (`last_entries`). A waiting
//! entry is recorded before the segment is written, and cleared when this
//! device's own segment naming its path is read in (`refresh::ingest`),
//! which also covers a segment that landed just before a crash.

use std::collections::{BTreeMap, BTreeSet};

use prost::Message;
use syncmax_engine::wire::{WireEntry, chunks_to_wire};
use syncmax_types::{ChunkId, ChunkRef};

use crate::cache::Cache;
use crate::peer::{CloudPeer, Result};
use crate::seal::bad;

impl CloudPeer {
    /// True if waiting entries are due for another try.
    pub(crate) fn pending_due(&self, now: i64) -> bool {
        self.up.pending && now >= self.up.retry_at
    }

    /// The waiting entries, and the next try a refresh round from now.
    pub(crate) fn take_pending(&mut self, now: i64) -> Result<Vec<WireEntry>> {
        if !self.pending_due(now) {
            return Ok(Vec::new());
        }
        self.up.retry_at = now + self.cfg.timing.refresh_every;
        self.cache
            .pending()?
            .iter()
            .map(|w| {
                WireEntry::decode(w.as_slice())
                    .map_err(|e| bad(format!("own pending entry: {e}")).into())
            })
            .collect()
    }
}

/// Indexes of the job's last entry for each path, in job order: an
/// earlier entry for the same path is superseded within the job.
pub(crate) fn last_entries(entries: &[WireEntry]) -> Vec<usize> {
    let mut last: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, w) in entries.iter().enumerate() {
        last.insert(&w.path, i);
    }
    let mut out: Vec<usize> = last.into_values().collect();
    out.sort_unstable();
    out
}

/// True if an entry's list lost a chunk, so it stays out of the segment.
pub(crate) fn is_dropped(list: &[ChunkRef], dropped: &BTreeSet<ChunkId>) -> bool {
    list.iter().any(|c| dropped.contains(&c.id))
}

/// Before the segment is written: each path whose last entry is left out
/// waits. Returns whether any entry waits.
pub(crate) fn record_pending(
    c: &Cache,
    entries: &[WireEntry],
    lists: &[Option<Vec<ChunkRef>>],
    dropped: &BTreeSet<ChunkId>,
) -> Result<bool> {
    for i in last_entries(entries) {
        let (w, list) = (&entries[i], lists[i].as_ref().expect("lists known"));
        // A zero id stands for a list the engine no longer has: that
        // version is gone for good, and a newer one follows in a batch.
        if !is_dropped(list, dropped) || list.iter().any(|c| c.id == ChunkId([0; 32])) {
            continue;
        }
        let mut e = w.clone();
        e.chunks = chunks_to_wire(list);
        e.list_inline = true;
        e.base_path = None;
        e.base_hash = Vec::new();
        e.sp_start = 0;
        e.sp_removed = 0;
        c.set_pending(&w.path, &e.encode_to_vec())?;
    }
    Ok(c.has_pending()?)
}
