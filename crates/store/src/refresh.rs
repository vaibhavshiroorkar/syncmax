//! Reading the store: every member's log chain, the pack list and the
//! other devices' GC condemnations, into the cache.
//!
//! A chain is read from the device's last known segment on. A segment
//! that is missing, fails its checks or does not name the one before as
//! its `prev` stops that chain; the chain counts as incomplete, and GC
//! deletes nothing until every chain is complete again (D18 G1).

use std::collections::{BTreeMap, BTreeSet};

use prost::Message;
use syncmax_chunker::{Splice, apply_splice, list_hash};
use syncmax_engine::wire::{WireEntry, chunks_from_wire, chunks_to_wire, hash32};
use syncmax_types::{ChunkId, ChunkRef, DeviceId};

use crate::format::{CondRecord, Segment};
use crate::layout::{LogKind, PackId};
use crate::peer::{CloudPeer, Error, Result};
use crate::seal::{Bad, bad};
use crate::segment::{chain_hash, decode};
use crate::store::StoreError;

#[derive(Default)]
struct Listing {
    segs: BTreeSet<u64>,
    snaps: BTreeSet<u64>,
}

impl CloudPeer {
    pub(crate) fn refresh(&mut self, now: i64) -> Result<()> {
        let mut by_dev: BTreeMap<DeviceId, Listing> = BTreeMap::new();
        for m in self.store.list(&self.layout.logs())? {
            if let Some((dev, n, kind)) = self.layout.parse_log(&m.path) {
                let l = by_dev.entry(dev).or_default();
                match kind {
                    LogKind::Seg => l.segs.insert(n),
                    LogKind::Snap => l.snaps.insert(n),
                };
            }
        }
        let mut complete = true;
        let mut news = false;
        let members: Vec<DeviceId> = self.cfg.members.iter().copied().collect();
        let empty = Listing::default();
        for dev in members {
            let l = by_dev.get(&dev).unwrap_or(&empty);
            let (done, grew) = self.read_chain(&dev, l)?;
            complete &= done;
            news |= grew;
        }
        let mut ids: Vec<PackId> = self
            .store
            .list(&self.layout.packs())?
            .iter()
            .filter_map(|m| self.layout.parse_pack(&m.path))
            .collect();
        ids.sort();
        let before = self.cache.listed()?;
        self.new_packs |= ids.iter().any(|id| before.binary_search(id).is_err());
        self.cache.set_listed(&ids)?;
        self.read_conds()?;
        self.chains_complete = complete;
        self.news = news;
        self.last_refresh = Some(now);
        self.status.last_refresh = Some(now);
        self.status.caught_up = complete && !news;
        Ok(())
    }

    /// Read `dev`'s chain past the cached tip. Returns (complete, grew).
    fn read_chain(&mut self, dev: &DeviceId, l: &Listing) -> Result<(bool, bool)> {
        let (mut n, mut hash) = self.cache.tip(dev)?.unwrap_or((0, [0; 32]));
        let mut grew = false;
        // Covered segments were compacted away: start from the snapshot.
        if !l.segs.contains(&(n + 1))
            && let Some(&s) = l.snaps.range(n + 1..).next_back()
        {
            match self.read_snapshot(dev, s) {
                Ok(Some(h)) => {
                    (n, hash) = (s, h);
                    grew = true;
                }
                Ok(None) => return Ok((false, grew)),
                Err(Error::Bad(e)) => return self.broken(dev, e, grew),
                Err(e) => return Err(e),
            }
        }
        while l.segs.contains(&(n + 1)) {
            let path = self.layout.log(dev, n + 1, LogKind::Seg);
            let bytes = match self.store.get(&path) {
                Ok(b) => b,
                Err(StoreError::NotFound(_)) => return Ok((false, grew)),
                Err(e) => return Err(e.into()),
            };
            let seg = match decode(&self.key, &self.layout, &self.cfg.folder, &path, &bytes) {
                Ok(s) if s.prev == hash => s,
                Ok(_) => return self.broken(dev, bad(format!("{path}: chain broken")), grew),
                Err(e) => return self.broken(dev, e, grew),
            };
            let h = chain_hash(&bytes);
            let mine = *dev == self.me;
            match self.cache.tx(|c| ingest(c, dev, &seg, &h, false, mine)) {
                Ok(()) => {}
                Err(Error::Bad(e)) => return self.broken(dev, e, grew),
                Err(e) => return Err(e),
            }
            (n, hash) = (n + 1, h);
            grew = true;
        }
        let beyond =
            l.segs.range(n + 1..).next().is_some() || l.snaps.range(n + 1..).next().is_some();
        Ok((!beyond, grew))
    }

    /// Replace `dev`'s state with its snapshot `n`. Returns the chain hash
    /// it stands for, or None if it is gone.
    fn read_snapshot(&mut self, dev: &DeviceId, n: u64) -> Result<Option<[u8; 32]>> {
        let path = self.layout.log(dev, n, LogKind::Snap);
        let bytes = match self.store.get(&path) {
            Ok(b) => b,
            Err(StoreError::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let seg = decode(&self.key, &self.layout, &self.cfg.folder, &path, &bytes)?;
        let h = h32(&seg.prev, "snapshot chain hash")?;
        let mine = *dev == self.me;
        self.cache.tx(|c| ingest(c, dev, &seg, &h, true, mine))?;
        Ok(Some(h))
    }

    fn broken(&mut self, dev: &DeviceId, e: Bad, grew: bool) -> Result<(bool, bool)> {
        let msg = format!("log of {}: {}", dev.short(), e.0);
        syncmax_types::log!(
            "cloud: a device's log is broken; reading stops there",
            "{msg}"
        );
        self.status.last_error = Some(msg);
        Ok((false, grew))
    }

    /// Other members' condemnation records (D18 G3), for W1 and G2.
    fn read_conds(&mut self) -> Result<()> {
        let listed = self.store.list(&self.layout.conds())?;
        for m in listed {
            let Some(runner) = self.layout.parse_cond(&m.path) else {
                continue;
            };
            if runner == self.me || !self.cfg.members.contains(&runner) {
                continue;
            }
            let bytes = match self.store.get(&m.path) {
                Ok(b) => b,
                Err(StoreError::NotFound(_)) => continue,
                Err(e) => return Err(e.into()),
            };
            let rec = self
                .key
                .open_signed(&runner, &m.path, &bytes)
                .and_then(|p| CondRecord::decode(p.as_slice()).map_err(|e| bad(e.to_string())))?;
            let items: Vec<(PackId, i64)> = rec
                .items
                .iter()
                .filter_map(|c| Some((c.pack.clone().try_into().ok()?, c.since)))
                .collect();
            self.cache.set_conds(&runner, &items)?;
        }
        Ok(())
    }
}

/// The full chunk list of a log entry: inline, or a splice against the
/// same device's earlier state.
fn full_list(c: &crate::cache::Cache, dev: &DeviceId, w: &WireEntry) -> Result<Vec<ChunkRef>> {
    if w.deleted {
        return Ok(Vec::new());
    }
    let list = if w.list_inline {
        refs(&w.chunks)?
    } else {
        let base_path = w
            .base_path
            .as_ref()
            .ok_or_else(|| bad(format!("{}: no list and no base", w.path)))?;
        let base_hash = h32(&w.base_hash, "base hash")?;
        let base = c
            .entry(dev, base_path)?
            .and_then(|b| WireEntry::decode(b.as_slice()).ok())
            .filter(|b| b.list_hash == base_hash)
            .ok_or_else(|| bad(format!("{}: splice base {base_path} not held", w.path)))?;
        let splice = Splice {
            start: w.sp_start,
            removed: w.sp_removed,
            added: refs(&w.chunks)?,
        };
        apply_splice(&refs(&base.chunks)?, &splice)
            .map_err(|_| bad(format!("{}: splice does not fit", w.path)))?
    };
    if list_hash(&list).as_slice() != w.list_hash || list.len() != w.chunk_count as usize {
        return Err(bad(format!("{}: list does not match its hash", w.path)).into());
    }
    Ok(list)
}

/// Record a segment (or a snapshot, which replaces the device's state).
pub(crate) fn ingest(
    c: &mut crate::cache::Cache,
    dev: &DeviceId,
    seg: &Segment,
    hash: &[u8; 32],
    snapshot: bool,
    mine: bool,
) -> Result<()> {
    if snapshot {
        c.clear_device(dev)?;
    }
    for p in &seg.packs {
        let id: PackId =
            p.id.clone()
                .try_into()
                .map_err(|_| Error::Bad(Bad("pack id length".into())))?;
        let chunks: Vec<(ChunkId, u64, u32)> = p
            .chunks
            .iter()
            .map(|ch| Ok((ChunkId(h32(&ch.id, "chunk id")?), ch.off, ch.len)))
            .collect::<std::result::Result<_, Bad>>()?;
        c.add_pack(&id, dev, p.size, &chunks)?;
    }
    for w in &seg.entries {
        syncmax_fs::names::check_safe(&w.path)
            .map_err(|e| bad(format!("unsafe path {:?}: {e}", w.path)))?;
        let list = full_list(c, dev, w)?;
        let mut full = w.clone();
        full.list_inline = !w.deleted;
        full.chunks = chunks_to_wire(&list);
        full.base_path = None;
        full.base_hash = Vec::new();
        full.sp_start = 0;
        full.sp_removed = 0;
        let lh = h32(&w.list_hash, "list hash")?;
        c.put_entry(dev, &w.path, &lh, w.deleted, &full.encode_to_vec())?;
        if mine && !snapshot {
            // A version of this path is committed: nothing waits for it.
            c.clear_pending(&w.path)?;
        }
    }
    if mine && snapshot {
        // Read back after a lost cache: do not write the same one again.
        // When it became readable is unknown, so it starts no compaction
        // (C1); the next snapshot does.
        if c.meta("snap_n")?.is_none_or(|k| k < seg.n as i64) {
            c.set_meta("snap_n", seg.n as i64)?;
            c.set_meta("snap_at", i64::MAX)?;
        }
    }
    if mine {
        // This device's own log says how far its uploads got.
        c.set_meta("up_index_id", seg.index_id as i64)?;
        c.set_meta("up_upto", seg.upto as i64)?;
    }
    c.set_tip(dev, seg.n, hash)?;
    Ok(())
}

fn h32(b: &[u8], what: &str) -> std::result::Result<[u8; 32], Bad> {
    hash32(b, what).map_err(|e| Bad(e.0))
}

fn refs(w: &[syncmax_engine::wire::WireChunk]) -> std::result::Result<Vec<ChunkRef>, Bad> {
    chunks_from_wire(w).map_err(|e| Bad(e.0))
}
