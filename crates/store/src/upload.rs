//! Uploading what the engine announces: one job at a time takes every
//! queued index batch, gets the full chunk lists, fetches from the engine
//! the chunks the store lacks, packs and uploads them, then commits one
//! log segment (D18 W1, W2):
//!
//! - a chunk is reused only if a listed, logged, uncondemned pack holds it;
//! - packs are read back before the segment that names them is written;
//! - the segment is read back before it counts as committed, and is
//!   written only within the commit window of the refresh W1 relied on.
//!   A job that misses the window is dropped and redone.
//!
//! An entry with a chunk the engine reports missing is left out of the
//! segment and waits for another try (`pending.rs`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use syncmax_chunker::{Splice, apply_splice, list_hash, splice_between};
use syncmax_engine::wire::{
    Chunks, Frame, GetChunks, GetList, IndexBatch, Kind, ListPart, WireEntry, chunks_from_wire,
    chunks_to_wire, hash32,
};
use syncmax_types::{ChunkId, ChunkRef};

use crate::format::{PackRec, Segment};
use crate::layout::LogKind;
use crate::pack::{PACK_TARGET, PackBuilder};
use crate::peer::{CloudPeer, Error, Result};
use crate::pending::{is_dropped, last_entries, record_pending};
use crate::refresh::ingest;
use crate::segment::{chain_hash, encode};
use crate::store::StoreError;

/// Chunk bytes asked of the engine and not yet answered.
const MAX_OUT: u64 = 16 << 20;
const PER_REQUEST: usize = 32;
/// Lists this short go into the log in full.
const SMALL_LIST: usize = 16;
const WRITE_TRIES: u32 = 3;

#[derive(Default)]
pub(crate) struct Upload {
    pub engine_index_id: u64,
    pub batches: VecDeque<IndexBatch>,
    job: Option<Job>,
    /// Entries wait in the cache for another try (`pending.rs`).
    pub pending: bool,
    pub retry_at: i64,
}

impl Upload {
    pub fn with_pending(pending: bool) -> Self {
        Self {
            pending,
            ..Self::default()
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some() || !self.batches.is_empty() || self.pending
    }

    pub fn reset(&mut self) {
        self.batches.clear();
        self.job = None;
    }
}

struct Job {
    /// The batches, kept so a dropped job can be redone.
    batches: Vec<IndexBatch>,
    upto: u64,
    index_id: u64,
    entries: Vec<WireEntry>,
    lists: Vec<Option<Vec<ChunkRef>>>,
    pages: BTreeMap<String, Vec<ChunkRef>>,
    /// Refresh time the reuse decisions (W1) rest on; set with `need`.
    refreshed_at: Option<i64>,
    need: VecDeque<(ChunkId, u32)>,
    asked: BTreeMap<u64, Vec<(ChunkId, u32)>>,
    bytes_out: u64,
    next_req: u64,
    dropped: BTreeSet<ChunkId>,
    packed: BTreeSet<ChunkId>,
    open: Option<PackBuilder>,
    full: Vec<PackBuilder>,
    packs: Vec<PackRec>,
    first_pack_at: Option<i64>,
}

impl CloudPeer {
    pub(crate) fn upload_step(&mut self, now: i64, out: &mut Vec<Frame>) -> Result<()> {
        if self.up.job.is_none() {
            let due = !self.up.batches.is_empty() || self.pending_due(now);
            if !due || self.engine.is_none() {
                return Ok(());
            }
            self.start_job(now, out)?;
        }
        let w = self.cfg.timing.commit_window;
        let job = self.up.job.as_ref().expect("job");
        let late = |t: Option<i64>| t.is_some_and(|t| now - t > w);
        if late(job.refreshed_at) || late(job.first_pack_at) {
            self.drop_job("missed the commit window");
            return Ok(());
        }
        if job.lists.iter().any(Option::is_none) {
            return Ok(());
        }
        if job.refreshed_at.is_none() {
            if self.last_refresh.is_none_or(|t| now - t > w / 4) {
                self.refresh(now)?;
            }
            self.plan_chunks()?;
        }
        self.request_chunks(out);
        self.upload_full_packs(now)?;
        let job = self.up.job.as_ref().expect("job");
        if job.need.is_empty() && job.asked.is_empty() {
            self.commit(now)?;
        }
        Ok(())
    }

    fn start_job(&mut self, now: i64, out: &mut Vec<Frame>) -> Result<()> {
        let batches: Vec<IndexBatch> = self.up.batches.drain(..).collect();
        let fresh: Vec<WireEntry> = batches.iter().flat_map(|b| b.entries.clone()).collect();
        // Waiting entries go first, so a newer version in a batch wins.
        let mut entries: Vec<WireEntry> = self
            .take_pending(now)?
            .into_iter()
            .filter(|p| !fresh.iter().any(|f| f.path == p.path))
            .collect();
        entries.extend(fresh);
        let committed = self.cache.meta("up_upto")?.unwrap_or(0) as u64;
        let mut lists = Vec::with_capacity(entries.len());
        for w in &entries {
            let list = self.known_list(w)?;
            if list.is_none() {
                out.push(Frame::new(Kind::GetList(GetList {
                    path: w.path.clone(),
                    list_hash: w.list_hash.clone(),
                })));
            }
            lists.push(list);
        }
        self.up.job = Some(Job {
            upto: batches.iter().map(|b| b.upto).max().unwrap_or(committed),
            index_id: self.up.engine_index_id,
            batches,
            entries,
            lists,
            pages: BTreeMap::new(),
            refreshed_at: None,
            need: VecDeque::new(),
            asked: BTreeMap::new(),
            bytes_out: 0,
            next_req: 0,
            dropped: BTreeSet::new(),
            packed: BTreeSet::new(),
            open: None,
            full: Vec::new(),
            packs: Vec::new(),
            first_pack_at: None,
        });
        Ok(())
    }

    /// The full list of an announced entry, if it came inline or splices
    /// onto a list the cache holds.
    fn known_list(&self, w: &WireEntry) -> Result<Option<Vec<ChunkRef>>> {
        if w.deleted {
            return Ok(Some(Vec::new()));
        }
        let hash = hash32(&w.list_hash, "list hash")?;
        let list = if w.list_inline {
            Some(chunks_from_wire(&w.chunks)?)
        } else if let Some(base_path) = &w.base_path {
            let base_hash = hash32(&w.base_hash, "base hash")?;
            let base = match self.cache.entry(&self.me, base_path)? {
                Some(b) => Some(b),
                None => self.cache.entry_by_hash(&base_hash)?,
            };
            let base = base
                .and_then(|b| prost::Message::decode(b.as_slice()).ok())
                .filter(|b: &WireEntry| b.list_hash == base_hash);
            match base {
                Some(b) => {
                    let s = Splice {
                        start: w.sp_start,
                        removed: w.sp_removed,
                        added: chunks_from_wire(&w.chunks)?,
                    };
                    apply_splice(&chunks_from_wire(&b.chunks)?, &s).ok()
                }
                None => None,
            }
        } else {
            None
        };
        Ok(list.filter(|l| list_hash(l) == hash && l.len() == w.chunk_count as usize))
    }

    pub(crate) fn on_list(&mut self, part: ListPart) -> Result<()> {
        let Some(job) = self.up.job.as_mut() else {
            return Ok(());
        };
        let mut list = job.pages.remove(&part.path).unwrap_or_default();
        list.extend(chunks_from_wire(&part.chunks)?);
        if !part.last {
            job.pages.insert(part.path, list);
            return Ok(());
        }
        for (w, slot) in job.entries.iter().zip(job.lists.iter_mut()) {
            if w.path != part.path || w.list_hash != part.list_hash || slot.is_some() {
                continue;
            }
            *slot = if part.missing {
                // The engine moved on; a newer batch carries this path.
                Some(vec![ChunkRef {
                    id: ChunkId([0; 32]),
                    len: 0,
                }])
            } else if list_hash(&list).as_slice() == part.list_hash.as_slice() {
                Some(list.clone())
            } else {
                return Err(Error::Engine(syncmax_engine::BadMessage(format!(
                    "list for {} does not match its hash",
                    part.path
                ))));
            };
        }
        Ok(())
    }

    /// Decide which chunks to upload (W1) once every list is known.
    fn plan_chunks(&mut self) -> Result<()> {
        let refreshed = self.last_refresh;
        let job = self.up.job.as_mut().expect("job");
        job.refreshed_at = refreshed;
        // A placeholder from a "missing" list answer drops its entry.
        job.dropped.insert(ChunkId([0; 32]));
        let mut seen = BTreeSet::new();
        for list in job.lists.iter().flatten() {
            for c in list {
                if job.dropped.contains(&c.id) || !seen.insert(c.id) {
                    continue;
                }
                if !self.cache.reusable(&c.id)? {
                    job.need.push_back((c.id, c.len));
                }
            }
        }
        Ok(())
    }

    fn request_chunks(&mut self, out: &mut Vec<Frame>) {
        let job = self.up.job.as_mut().expect("job");
        while job.bytes_out < MAX_OUT && !job.need.is_empty() {
            let n = job.need.len().min(PER_REQUEST);
            let batch: Vec<(ChunkId, u32)> = job.need.drain(..n).collect();
            job.next_req += 1;
            job.bytes_out += batch.iter().map(|(_, l)| u64::from(*l)).sum::<u64>();
            out.push(Frame::new(Kind::GetChunks(GetChunks {
                req: job.next_req,
                ids: batch.iter().map(|(id, _)| id.as_bytes().to_vec()).collect(),
            })));
            job.asked.insert(job.next_req, batch);
        }
    }

    pub(crate) fn on_chunks(&mut self, c: Chunks) -> Result<()> {
        let Some(job) = self.up.job.as_mut() else {
            return Ok(());
        };
        let Some(asked) = job.asked.remove(&c.req) else {
            return Ok(());
        };
        job.bytes_out -= asked.iter().map(|(_, l)| u64::from(*l)).sum::<u64>();
        let lens: BTreeMap<ChunkId, u32> = asked.iter().copied().collect();
        let mut answered = BTreeSet::new();
        for item in c.items {
            let id = ChunkId(hash32(&item.id, "chunk id")?);
            let Some(&len) = lens.get(&id) else { continue };
            answered.insert(id);
            if item.missing {
                job.dropped.insert(id);
                continue;
            }
            if item.data.len() != len as usize || !self.chunk_key.verify(&id, &item.data) {
                job.need.push_front((id, len));
                continue;
            }
            if job.packed.insert(id) {
                let pack = job
                    .open
                    .get_or_insert_with(|| PackBuilder::new(&mut self.rng));
                pack.add(&self.key, &mut self.rng, &id, &item.data);
                if pack.len() >= PACK_TARGET {
                    job.full.push(job.open.take().expect("open pack"));
                }
            }
        }
        for (id, len) in asked {
            if !answered.contains(&id) {
                job.need.push_front((id, len));
            }
        }
        Ok(())
    }

    fn upload_full_packs(&mut self, now: i64) -> Result<()> {
        let job = self.up.job.as_mut().expect("job");
        let full = std::mem::take(&mut job.full);
        for p in full {
            self.put_pack(p, now)?;
        }
        Ok(())
    }

    /// Write a pack and read its tail back (a lost write shows there).
    /// The builder is gone after this, so a failure drops the whole job:
    /// its chunks would otherwise count as packed, and a segment could
    /// name chunks in no pack.
    fn put_pack(&mut self, p: PackBuilder, now: i64) -> Result<()> {
        let r = self.try_put_pack(p, now);
        if r.is_err() {
            self.drop_job("a pack write failed");
        }
        r
    }

    fn try_put_pack(&mut self, p: PackBuilder, now: i64) -> Result<()> {
        let path = self.layout.pack(&p.id);
        let (bytes, rec) = p.finish(&self.key, &mut self.rng);
        let tail = bytes.len() as u64 - 4;
        let job = self.up.job.as_mut().expect("job");
        job.first_pack_at.get_or_insert(now);
        for _ in 0..WRITE_TRIES {
            self.store.put(&path, &bytes)?;
            match self.store.get_range(&path, tail, 4) {
                Ok(t) if t == bytes[tail as usize..] => {
                    self.up.job.as_mut().expect("job").packs.push(rec);
                    self.status.packs_written += 1;
                    return Ok(());
                }
                Ok(_) | Err(StoreError::NotFound(_)) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(StoreError::Other(format!(
            "{path}: write did not land after {WRITE_TRIES} tries"
        ))
        .into())
    }

    fn drop_job(&mut self, why: &str) {
        if let Some(job) = self.up.job.take() {
            syncmax_types::log!("cloud: upload dropped; redoing it", "{why}");
            for b in job.batches.into_iter().rev() {
                self.up.batches.push_front(b);
            }
        }
        self.force_refresh = true;
    }

    /// Write the job's segment, read it back, and record it (W2).
    fn commit(&mut self, now: i64) -> Result<()> {
        if let Some(p) = self.up.job.as_mut().and_then(|j| j.open.take()) {
            self.put_pack(p, now)?;
        }
        let job = self.up.job.as_ref().expect("job");
        let w = self.cfg.timing.commit_window;
        if [job.refreshed_at, job.first_pack_at]
            .iter()
            .flatten()
            .any(|t| now - t > w)
        {
            self.drop_job("missed the commit window");
            return Ok(());
        }
        let entries = self.log_entries(job)?;
        let (index_id, upto) = (job.index_id, job.upto);
        if entries.is_empty() && job.packs.is_empty() {
            self.up.pending = record_pending(&self.cache, &job.entries, &job.lists, &job.dropped)?;
            self.cache.set_meta("up_index_id", index_id as i64)?;
            self.cache.set_meta("up_upto", upto as i64)?;
            self.up.job = None;
            return Ok(());
        }
        let (n, prev) = self.cache.tip(&self.me)?.unwrap_or((0, [0; 32]));
        let path = self.layout.log(&self.me, n + 1, LogKind::Seg);
        // A segment already there was written before a crash and missed by
        // a stale list; read it first rather than overwrite it.
        match self.store.get(&path) {
            Err(StoreError::NotFound(_)) => {}
            Ok(_) => {
                self.drop_job("found a segment written before a restart");
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        }
        let seg = Segment {
            folder: self.cfg.folder.as_bytes().to_vec(),
            device: self.me.as_bytes().to_vec(),
            n: n + 1,
            prev: prev.to_vec(),
            index_id,
            upto,
            written_at: now,
            packs: job.packs.clone(),
            entries,
            snapshot: false,
        };
        let job = self.up.job.as_ref().expect("job");
        // Recorded first: the segment may land and the device crash.
        self.up.pending = record_pending(&self.cache, &job.entries, &job.lists, &job.dropped)?;
        let bytes = encode(&self.key, &self.dev, &mut self.rng, &self.layout, &seg);
        self.put_verified(&path, &bytes)?;
        let h = chain_hash(&bytes);
        let me = self.me;
        self.cache.tx(|c| ingest(c, &me, &seg, &h, false, true))?;
        self.up.pending = self.cache.has_pending()?;
        self.status.segments_written += 1;
        self.up.job = None;
        Ok(())
    }

    /// Put, then read the whole object back and compare.
    pub(crate) fn put_verified(&mut self, path: &str, bytes: &[u8]) -> Result<()> {
        for _ in 0..WRITE_TRIES {
            self.store.put(path, bytes)?;
            match self.store.get(path) {
                Ok(b) if b == bytes => return Ok(()),
                Ok(_) | Err(StoreError::NotFound(_)) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(StoreError::Other(format!(
            "{path}: write did not land after {WRITE_TRIES} tries"
        ))
        .into())
    }

    /// The job's entries as the log holds them: the last for each path,
    /// if its chunks all arrived, its list as a splice against this
    /// device's logged state for the path when that is shorter.
    fn log_entries(&self, job: &Job) -> Result<Vec<WireEntry>> {
        let mut out = Vec::new();
        for i in last_entries(&job.entries) {
            let w = &job.entries[i];
            let list = job.lists[i].as_ref().expect("lists known before commit");
            if is_dropped(list, &job.dropped) {
                continue;
            }
            let mut e = w.clone();
            e.base_path = None;
            e.base_hash = Vec::new();
            e.sp_start = 0;
            e.sp_removed = 0;
            e.chunks = Vec::new();
            e.list_inline = !w.deleted;
            if !w.deleted {
                let base = self.my_list(&w.path)?;
                e.chunks = chunks_to_wire(list);
                if let Some(base) = base.filter(|_| list.len() > SMALL_LIST) {
                    let s = splice_between(&base, list);
                    if s.added.len() < list.len() {
                        e.list_inline = false;
                        e.base_path = Some(w.path.clone());
                        e.base_hash = list_hash(&base).to_vec();
                        e.sp_start = s.start;
                        e.sp_removed = s.removed;
                        e.chunks = chunks_to_wire(&s.added);
                    }
                }
            }
            out.push(e);
        }
        Ok(out)
    }

    /// This device's logged list for `path`, if it has a live one.
    fn my_list(&self, path: &str) -> Result<Option<Vec<ChunkRef>>> {
        let Some(b) = self.cache.entry(&self.me, path)? else {
            return Ok(None);
        };
        let w: WireEntry = prost::Message::decode(b.as_slice())
            .map_err(|e| Error::Config(format!("cache entry {path}: {e}")))?;
        if w.deleted {
            return Ok(None);
        }
        Ok(Some(chunks_from_wire(&w.chunks)?))
    }
}
