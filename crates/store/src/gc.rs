//! Garbage collection (D18). Any number of devices may run it at once:
//! safety rests on the rules below, not on the lease, which only keeps
//! two devices from doing the same work.
//!
//! One run: refresh (a fresh mark, G1), decide which packs are removable
//! (G2), record condemnations and read the record back (G3), delete packs
//! condemned for at least G that are still removable (G4). This device's
//! condemnation times live in its cache, never read back from the store
//! (G5).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use prost::Message;
use syncmax_engine::wire::{WireEntry, chunks_from_wire};
use syncmax_types::{ChunkId, DeviceId};

use crate::format::{CondRecord, Condemned, Lease};
use crate::layout::PackId;
use crate::peer::{CloudPeer, Error, Result};
use crate::store::StoreError;

#[derive(Default)]
pub(crate) struct GcState {
    last_run: Option<i64>,
    /// When this device wrote its lease and is waiting to check it.
    lease_written: Option<i64>,
}

impl CloudPeer {
    pub(crate) fn gc_step(&mut self, now: i64) -> Result<()> {
        let t = self.cfg.timing.clone();
        if self.gc.last_run.is_some_and(|r| now - r < t.gc_every) {
            return Ok(());
        }
        match self.gc.lease_written {
            None => {
                if self.other_lease(now)?.is_some() {
                    self.gc.last_run = Some(now);
                    return Ok(());
                }
                self.write_lease(now + t.lease_ttl)?;
                self.gc.lease_written = Some(now);
                Ok(())
            }
            Some(at) if now - at < t.lease_wait => Ok(()),
            Some(at) => {
                self.gc.lease_written = None;
                self.gc.last_run = Some(now);
                let mine = (at, self.me);
                if let Some(other) = self.other_lease(now)?
                    && other < mine
                {
                    // Someone else started first: let them.
                    self.store.delete(&self.layout.lease(&self.me))?;
                    return Ok(());
                }
                let r = self.gc_run(now);
                self.store.delete(&self.layout.lease(&self.me))?;
                r
            }
        }
    }

    /// The earliest unexpired lease of another device: (start, device).
    fn other_lease(&mut self, now: i64) -> Result<Option<(i64, DeviceId)>> {
        let mut best = None;
        for m in self.store.list(&self.layout.leases())? {
            let Some(dev) = self.layout.parse_lease(&m.path) else {
                continue;
            };
            if dev == self.me || !self.cfg.members.contains(&dev) {
                continue;
            }
            let bytes = match self.store.get(&m.path) {
                Ok(b) => b,
                Err(StoreError::NotFound(_)) => continue,
                Err(e) => return Err(e.into()),
            };
            let lease = match self.key.open_signed(&dev, &m.path, &bytes).and_then(|p| {
                Lease::decode(p.as_slice()).map_err(|e| crate::seal::bad(e.to_string()))
            }) {
                Ok(l) => l,
                Err(e) => {
                    // Advisory only: a lease that fails its checks is ignored.
                    syncmax_types::log!("cloud: ignoring a lease", "{}: {}", m.path, e.0);
                    continue;
                }
            };
            if lease.expires <= now {
                continue;
            }
            let start = lease.expires - self.cfg.timing.lease_ttl;
            let cand = (start, dev);
            if best.is_none_or(|b| cand < b) {
                best = Some(cand);
            }
        }
        Ok(best)
    }

    fn write_lease(&mut self, expires: i64) -> Result<()> {
        let path = self.layout.lease(&self.me);
        let msg = Lease {
            device: self.me.as_bytes().to_vec(),
            expires,
        }
        .encode_to_vec();
        let bytes = self.key.seal_signed(&mut self.rng, &self.dev, &path, &msg);
        self.store.put(&path, &bytes)?;
        Ok(())
    }

    fn gc_run(&mut self, now: i64) -> Result<()> {
        self.refresh(now)?;
        if !self.chains_complete {
            return Ok(()); // G1
        }
        // G6: a deleted pack stays on record until no list can show it.
        self.cache.prune_gone(now - 2 * self.cfg.timing.staleness)?;
        let removable = self.mark()?;
        // G3: keep removable packs condemned, add new ones, withdraw the rest.
        let old: BTreeMap<PackId, Option<i64>> = self.cache.my_conds()?.into_iter().collect();
        let conds: Vec<(PackId, Option<i64>)> = removable
            .iter()
            .map(|p| (*p, old.get(p).copied().flatten()))
            .collect();
        self.cache.set_my_conds(&conds)?;
        self.write_conds(now, &conds)?;
        let verified: Vec<(PackId, Option<i64>)> = conds
            .iter()
            .map(|(p, s)| (*p, Some(s.unwrap_or(now))))
            .collect();
        self.cache.set_my_conds(&verified)?;
        // G4: delete what has been condemned for at least G.
        let grace = self.cfg.timing.grace;
        let mut deleted = Vec::new();
        for (p, since) in &verified {
            if since.is_some_and(|s| now - s >= grace) {
                self.store.delete(&self.layout.pack(p))?;
                self.cache.forget_pack(p)?;
                self.cache.add_gone(p, now)?;
                self.status.packs_deleted += 1;
                deleted.push(*p);
            }
        }
        if !deleted.is_empty() {
            let left: Vec<(PackId, Option<i64>)> = verified
                .into_iter()
                .filter(|(p, _)| !deleted.contains(p))
                .collect();
            self.write_conds(now, &left)?;
            let listed: Vec<PackId> = self
                .cache
                .listed()?
                .into_iter()
                .filter(|p| !deleted.contains(p))
                .collect();
            self.cache.set_listed(&listed)?;
        }
        Ok(())
    }

    /// G2: which listed packs are removable, taken in id order. A pack
    /// counts as condemned while another device condemns it, once this
    /// run found it removable, while this device's earlier condemnation
    /// waits to be judged in this run, or after this device deleted it
    /// (G6: a stale list may still show it).
    fn mark(&self) -> Result<BTreeSet<PackId>> {
        let live = self.live_chunks()?;
        let logged: BTreeSet<PackId> = self.cache.packs()?.into_iter().map(|(p, _)| p).collect();
        let gone: BTreeSet<PackId> = self.cache.gone()?.into_iter().map(|(p, _)| p).collect();
        let listed: Vec<PackId> = self
            .cache
            .listed()?
            .into_iter()
            .filter(|p| !gone.contains(p))
            .collect();
        let others: BTreeSet<PackId> = self.cache.condemned_by_others()?.into_iter().collect();
        let mut pending: BTreeSet<PackId> =
            self.cache.my_conds()?.into_iter().map(|(p, _)| p).collect();
        // Live chunks of each listed, logged pack, and where each sits.
        let mut holders: BTreeMap<ChunkId, BTreeSet<PackId>> = BTreeMap::new();
        let mut contents: BTreeMap<PackId, Vec<ChunkId>> = BTreeMap::new();
        for p in listed.iter().filter(|p| logged.contains(*p)) {
            let mine: Vec<ChunkId> = self
                .cache
                .pack_chunks(p)?
                .into_iter()
                .filter(|c| live.contains(c))
                .collect();
            for c in &mine {
                holders.entry(*c).or_default().insert(*p);
            }
            contents.insert(*p, mine);
        }
        let mut removable = BTreeSet::new();
        for p in &listed {
            pending.remove(p);
            let blocked =
                |q: &PackId| others.contains(q) || removable.contains(q) || pending.contains(q);
            // An orphan (in no log) has no known live chunk.
            let ok = contents.get(p).is_none_or(|chunks| {
                chunks
                    .iter()
                    .all(|c| holders[c].iter().any(|q| q != p && !blocked(q)))
            });
            if ok {
                removable.insert(*p);
            }
        }
        Ok(removable)
    }

    /// Chunks named by a non-deleted entry in any device's latest state.
    fn live_chunks(&self) -> Result<HashSet<ChunkId>> {
        let mut live = HashSet::new();
        let mut err = None;
        self.cache.for_each_entry(|_, wire| {
            let list = WireEntry::decode(wire)
                .map_err(|e| e.to_string())
                .and_then(|w| chunks_from_wire(&w.chunks).map_err(|e| e.0));
            match list {
                Ok(list) => live.extend(list.into_iter().map(|c| c.id)),
                Err(e) => err = Some(e),
            }
        })?;
        match err {
            // A cache entry this device wrote itself fails to decode: stop.
            Some(e) => Err(Error::Bad(crate::seal::bad(format!("cache entry: {e}")))),
            None => Ok(live),
        }
    }

    /// Write this device's record: its condemnations, and the packs it
    /// deleted within 2S (G6), which stay condemned for writers whose
    /// list still shows them.
    fn write_conds(&mut self, now: i64, items: &[(PackId, Option<i64>)]) -> Result<()> {
        let path = self.layout.cond(&self.me);
        let gone = self.cache.gone()?;
        let msg = CondRecord {
            runner: self.me.as_bytes().to_vec(),
            written_at: now,
            items: items
                .iter()
                .map(|(p, s)| (*p, s.unwrap_or(now)))
                .chain(gone)
                .map(|(p, since)| Condemned {
                    pack: p.to_vec(),
                    since,
                })
                .collect(),
        }
        .encode_to_vec();
        let bytes = self.key.seal_signed(&mut self.rng, &self.dev, &path, &msg);
        self.put_verified(&path, &bytes)
    }
}
