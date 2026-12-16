//! Log compaction (M3 step 7). Every `snap_every` segments a device writes
//! a snapshot: its whole state at segment n, with every pack its log ever
//! recorded. A reader whose next segment is gone starts from the snapshot.
//!
//! C1 (D18): the segments a snapshot covers are deleted only once the
//! snapshot has been readable for S. A list stale by at most S then shows
//! either the segments or the snapshot, so no mark sees a chain that looks
//! complete but is old.
//!
//! The snapshot keeps every pack this device's log recorded, even ones it
//! no longer uses: another device may reuse a chunk in one of them (W1)
//! without recording the pack itself, and a pack in no log is garbage
//! (G2).

use prost::Message;
use syncmax_engine::wire::WireEntry;

use crate::format::{PackChunk, PackRec, Segment};
use crate::layout::LogKind;
use crate::peer::{CloudPeer, Result};
use crate::segment::encode;

impl CloudPeer {
    /// Write a snapshot if `snap_every` segments piled up since the last.
    /// Called on every work round, so a failed write is retried.
    pub(crate) fn maybe_snapshot(&mut self, now: i64) -> Result<()> {
        let Some((n, hash)) = self.cache.tip(&self.me)? else {
            return Ok(());
        };
        let last = self.cache.meta("snap_n")?.unwrap_or(0) as u64;
        if n < last + self.cfg.timing.snap_every {
            return Ok(());
        }
        let seg = self.snapshot_at(n, &hash, now)?;
        let path = self.layout.log(&self.me, n, LogKind::Snap);
        let bytes = encode(&self.key, &self.dev, &mut self.rng, &self.layout, &seg);
        self.put_verified(&path, &bytes)?;
        // Read back just now: C1 counts S from here.
        self.cache.set_meta("snap_n", n as i64)?;
        self.cache.set_meta("snap_at", now)?;
        self.status.snapshots_written += 1;
        Ok(())
    }

    /// This device's state at its segment `n`, from the cache.
    fn snapshot_at(&self, n: u64, hash: &[u8; 32], now: i64) -> Result<Segment> {
        let mut packs = Vec::new();
        for (id, size) in self.cache.device_packs(&self.me)? {
            let chunks = self
                .cache
                .pack_locs(&id)?
                .into_iter()
                .map(|(c, off, len)| PackChunk {
                    id: c.as_bytes().to_vec(),
                    off,
                    len,
                })
                .collect();
            packs.push(PackRec {
                id: id.to_vec(),
                size,
                chunks,
            });
        }
        let entries = self
            .cache
            .device_entries(&self.me)?
            .iter()
            .map(|w| WireEntry::decode(w.as_slice()))
            .collect::<std::result::Result<_, _>>()
            .map_err(|e| crate::seal::bad(format!("own cache entry: {e}")))?;
        Ok(Segment {
            folder: self.cfg.folder.as_bytes().to_vec(),
            device: self.me.as_bytes().to_vec(),
            n,
            // A snapshot stands for segment n: it carries n's chain hash.
            prev: hash.to_vec(),
            index_id: self.cache.meta("up_index_id")?.unwrap_or(0) as u64,
            upto: self.cache.meta("up_upto")?.unwrap_or(0) as u64,
            written_at: now,
            packs,
            entries,
            snapshot: true,
        })
    }

    /// C1: delete what the latest snapshot covers, once it has been
    /// readable for S.
    pub(crate) fn compact_step(&mut self, now: i64) -> Result<()> {
        let (Some(n), Some(at)) = (self.cache.meta("snap_n")?, self.cache.meta("snap_at")?) else {
            return Ok(());
        };
        let done = self.cache.meta("compacted_n")?.unwrap_or(0);
        if done >= n || now.saturating_sub(at) < self.cfg.timing.staleness {
            return Ok(());
        }
        let n = n as u64;
        let mine = format!("{}{}/", self.layout.logs(), self.me);
        for m in self.store.list(&mine)? {
            let covered = match self.layout.parse_log(&m.path) {
                Some((dev, k, LogKind::Seg)) => dev == self.me && k <= n,
                Some((dev, k, LogKind::Snap)) => dev == self.me && k < n,
                None => false,
            };
            if covered {
                self.store.delete(&m.path)?;
            }
        }
        self.cache.set_meta("compacted_n", n as i64)?;
        Ok(())
    }
}
