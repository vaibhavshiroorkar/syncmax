//! The cloud peer as the engine sees it: one more peer, with an id derived
//! from the folder and the store, that speaks the engine's frames (plan,
//! choice 2). Toward the engine it serves what other devices wrote to the
//! store; what the engine announces to it, it uploads.
//!
//! Frames from the engine are only queued in [`CloudPeer::handle`]; every
//! store call happens in [`CloudPeer::work`], so a slow or failing store
//! never blocks the frame path, and failures back off in one place.

use std::collections::{BTreeSet, VecDeque};

use prost::Message;
use rand::Rng;
use rand::rngs::StdRng;
use syncmax_chunker::{ChunkKey, list_hash};
use syncmax_crypto::{DeviceKey, FolderKey};
use syncmax_engine::wire::{
    self, BadMessage, Chunks, Frame, GetChunks, GetList, Hello, IndexBatch, Kind, ListPart,
    WireEntry, chunks_from_wire, chunks_to_wire, hash32,
};
use syncmax_types::{DeviceId, FolderId};

use crate::cache::{Cache, DbError};
use crate::layout::Layout;
use crate::seal::{Bad, DataKey};
use crate::store::{Store, StoreError};
use crate::upload::Upload;

const NS_HOUR: i64 = 3600 * 1_000_000_000;
const NS_DAY: i64 = 24 * NS_HOUR;
const BATCH_ENTRIES: usize = 500;
const LIST_PAGE: usize = 4096;
const BACKOFF_MIN: i64 = 2_000_000_000;
const BACKOFF_MAX: i64 = 300_000_000_000;

/// D18's bounds and how often things run, all in ns.
#[derive(Debug, Clone)]
pub struct Timing {
    /// G: a condemned pack waits this long before it may be deleted.
    pub grace: i64,
    /// W: a batch must commit within this long of the refresh it used.
    pub commit_window: i64,
    /// S: how stale a list may be, plus clock skew between devices.
    pub staleness: i64,
    pub refresh_every: i64,
    pub gc_every: i64,
    /// Wait between writing the advisory lease and checking it.
    pub lease_wait: i64,
    pub lease_ttl: i64,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            grace: 7 * NS_DAY,
            commit_window: NS_DAY,
            staleness: NS_HOUR,
            refresh_every: 60_000_000_000,
            gc_every: NS_DAY,
            lease_wait: 10_000_000_000,
            lease_ttl: 6 * NS_HOUR,
        }
    }
}

impl Timing {
    /// D18 holds only if G > W + 2S.
    pub fn safe(&self) -> bool {
        self.grace > self.commit_window + 2 * self.staleness
    }
}

#[derive(Clone)]
pub struct CloudConfig {
    pub folder: FolderId,
    pub folder_key: FolderKey,
    /// Names the store; two stores of one folder get different peer ids.
    pub store_name: String,
    /// Devices whose logs are read: the folder's members, this one too.
    pub members: BTreeSet<DeviceId>,
    pub timing: Timing,
    /// Run GC on this device (D18). Any number of devices may.
    pub gc: bool,
    /// Tests only: accept timing that breaks D18, to show the simulator
    /// catches the chunk that loses.
    pub unsafe_gc: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cloud cache: {0}")]
    Db(#[from] DbError),
    #[error("cloud store: {0}")]
    Store(#[from] StoreError),
    #[error(transparent)]
    Bad(#[from] Bad),
    #[error(transparent)]
    Engine(#[from] BadMessage),
    #[error("cloud peer: {0}")]
    Config(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// The engine's side of the link, once its hello arrived.
pub(crate) struct EngineSide {
    /// Highest `mseq` sent to the engine.
    pub sent: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CloudStatus {
    /// Changes from the engine not yet committed to the store.
    pub uploading: bool,
    /// The last refresh found nothing new and every chain complete.
    pub caught_up: bool,
    pub last_refresh: Option<i64>,
    pub last_error: Option<String>,
    pub segments_written: u64,
    pub packs_written: u64,
    pub packs_deleted: u64,
}

pub struct CloudPeer {
    pub(crate) cfg: CloudConfig,
    pub(crate) dev: DeviceKey,
    pub(crate) me: DeviceId,
    pub(crate) key: DataKey,
    pub(crate) chunk_key: ChunkKey,
    pub(crate) layout: Layout,
    pub(crate) store: Box<dyn Store>,
    pub(crate) cache: Cache,
    pub(crate) rng: StdRng,
    pub(crate) engine: Option<EngineSide>,
    pub(crate) up: Upload,
    reads: VecDeque<GetChunks>,
    pub(crate) last_refresh: Option<i64>,
    pub(crate) force_refresh: bool,
    /// Chains of every member were complete at the last refresh (G1).
    pub(crate) chains_complete: bool,
    /// The last refresh brought new entries or packs.
    pub(crate) news: bool,
    pub(crate) new_packs: bool,
    backoff_until: i64,
    backoff: i64,
    pub(crate) status: CloudStatus,
    pub(crate) gc: crate::gc::GcState,
}

impl CloudPeer {
    pub fn new(
        cfg: CloudConfig,
        dev: DeviceKey,
        store: Box<dyn Store>,
        cache: Cache,
        mut rng: StdRng,
    ) -> Result<Self> {
        if !cfg.timing.safe() && !cfg.unsafe_gc {
            return Err(Error::Config(
                "timing breaks D18: grace must exceed commit window + 2 x staleness".into(),
            ));
        }
        if cache.meta("index_id")?.is_none() {
            // The merged view's index id: new for a new cache, so an
            // engine that remembers another cache's sequence starts over.
            let id = (rng.random::<u64>() >> 1) as i64;
            cache.set_meta("index_id", id.max(1))?;
        }
        let me = dev.id();
        let mut members = cfg.members.clone();
        members.insert(me);
        let cfg = CloudConfig { members, ..cfg };
        let pending = cache.has_pending()?;
        Ok(Self {
            key: DataKey::from_folder(&cfg.folder_key),
            chunk_key: cfg.folder_key.chunk_key(),
            layout: Layout::new(&cfg.folder),
            me,
            dev,
            store,
            cache,
            rng,
            engine: None,
            up: Upload::with_pending(pending),
            reads: VecDeque::new(),
            last_refresh: None,
            force_refresh: true,
            chains_complete: false,
            news: false,
            new_packs: false,
            backoff_until: i64::MIN,
            backoff: BACKOFF_MIN,
            status: CloudStatus::default(),
            gc: Default::default(),
            cfg,
        })
    }

    /// The id the engine knows this peer by.
    pub fn peer_id(&self) -> DeviceId {
        peer_id(&self.cfg.folder, &self.cfg.store_name)
    }

    pub fn status(&self) -> CloudStatus {
        let mut s = self.status.clone();
        s.uploading = self.up.busy();
        s
    }

    /// The engine connected: our hello, asking for its changes after the
    /// last batch committed to the store.
    pub fn connected(&mut self) -> Result<Frame> {
        self.disconnected();
        // A device coming online looks for news at once.
        self.force_refresh = true;
        Ok(Frame::new(Kind::Hello(Hello {
            folder: self.cfg.folder.as_bytes().to_vec(),
            protocol: wire::PROTOCOL,
            index_id: self.cache.meta("index_id")?.unwrap_or(0) as u64,
            since_index_id: self.cache.meta("up_index_id")?.unwrap_or(0) as u64,
            since: self.cache.meta("up_upto")?.unwrap_or(0) as u64,
        })))
    }

    /// The link dropped: anything waiting on the engine starts over from
    /// the committed point when it is back.
    pub fn disconnected(&mut self) {
        self.engine = None;
        self.up.reset();
        self.reads.clear();
    }

    /// A frame from the engine. Answers that need the store wait for
    /// [`CloudPeer::work`].
    pub fn handle(&mut self, frame: Frame) -> Result<Vec<Frame>> {
        match frame.kind {
            Some(Kind::Hello(h)) => {
                if h.folder != self.cfg.folder.as_bytes() || h.protocol != wire::PROTOCOL {
                    return Err(BadMessage("hello for another folder or protocol".into()).into());
                }
                let mine = self.cache.meta("index_id")?.unwrap_or(0) as u64;
                let sent = if h.since_index_id == mine { h.since } else { 0 };
                self.engine = Some(EngineSide { sent });
                self.up.engine_index_id = h.index_id;
                Ok(Vec::new())
            }
            Some(Kind::Index(b)) => {
                self.up.batches.push_back(b);
                Ok(Vec::new())
            }
            Some(Kind::GetList(g)) => self.serve_list(&g),
            Some(Kind::List(p)) => self.on_list(p).map(|()| Vec::new()),
            Some(Kind::GetChunks(g)) => {
                self.reads.push_back(g);
                Ok(Vec::new())
            }
            Some(Kind::Chunks(c)) => self.on_chunks(c).map(|()| Vec::new()),
            None => Err(BadMessage("empty frame".into()).into()),
        }
    }

    /// Do what is due: refresh, tell the engine what is new, answer chunk
    /// requests, upload, collect garbage. A store failure backs off and is
    /// retried; only a simulated crash or a cache failure is an error.
    pub fn work(&mut self, now: i64) -> Result<Vec<Frame>> {
        let mut out = Vec::new();
        if now < self.backoff_until {
            return Ok(out);
        }
        match self.work_inner(now, &mut out) {
            Ok(()) => {
                self.backoff = BACKOFF_MIN;
                Ok(out)
            }
            Err(Error::Store(StoreError::Other(e))) => {
                self.status.last_error = Some(e);
                self.backoff_until = now + self.backoff;
                self.backoff = (self.backoff * 2).min(BACKOFF_MAX);
                Ok(out)
            }
            Err(Error::Store(StoreError::NotFound(p))) => {
                // A stale list named an object that is gone: list again.
                self.force_refresh = true;
                self.status.last_error = Some(format!("not found: {p}"));
                Ok(out)
            }
            Err(e) => Err(e),
        }
    }

    fn work_inner(&mut self, now: i64, out: &mut Vec<Frame>) -> Result<()> {
        let due = self
            .last_refresh
            .is_none_or(|t| now - t >= self.cfg.timing.refresh_every);
        if self.force_refresh || due {
            self.force_refresh = false;
            self.refresh(now)?;
        }
        self.announce(out)?;
        self.serve_reads(out)?;
        self.upload_step(now, out)?;
        if self.cfg.gc {
            self.gc_step(now)?;
        }
        Ok(())
    }

    /// Index batches of other devices' entries the engine has not seen.
    fn announce(&mut self, out: &mut Vec<Frame>) -> Result<()> {
        let Some(side) = self.engine.as_mut() else {
            return Ok(());
        };
        let mut sent_any = false;
        loop {
            let rows = self.cache.entries_since(side.sent, BATCH_ENTRIES)?;
            let Some(last) = rows.last() else { break };
            let upto = last.0;
            let mut entries = Vec::new();
            for (_, dev, wire) in rows.iter().filter(|r| r.1 != self.me) {
                let mut w = WireEntry::decode(wire.as_slice())
                    .map_err(|e| Error::Config(format!("cache entry of {}: {e}", dev.short())))?;
                if w.chunks.len() > wire::INLINE_LIST_MAX {
                    // Too long to inline: the engine asks with GetList.
                    w.chunks.clear();
                    w.list_inline = false;
                }
                entries.push(w);
            }
            side.sent = upto;
            if !entries.is_empty() {
                sent_any = true;
                out.push(Frame::new(Kind::Index(IndexBatch { entries, upto })));
            }
        }
        if self.new_packs && !sent_any {
            // New packs may hold chunks the engine set aside as missing; an
            // index batch, even an empty one, makes it try again.
            out.push(Frame::new(Kind::Index(IndexBatch {
                entries: Vec::new(),
                upto: side.sent,
            })));
        }
        self.new_packs = false;
        Ok(())
    }

    fn serve_list(&self, g: &GetList) -> Result<Vec<Frame>> {
        let hash = hash32(&g.list_hash, "list hash")?;
        let list = match self.cache.entry_by_hash(&hash)? {
            Some(w) => {
                let w = WireEntry::decode(w.as_slice())
                    .map_err(|e| Error::Config(format!("cache entry: {e}")))?;
                Some(chunks_from_wire(&w.chunks)?)
            }
            None => None,
        };
        let page = |chunks, last, missing| {
            Frame::new(Kind::List(ListPart {
                path: g.path.clone(),
                list_hash: g.list_hash.clone(),
                chunks,
                last,
                missing,
            }))
        };
        let Some(list) = list.filter(|l| list_hash(l) == hash) else {
            return Ok(vec![page(Vec::new(), true, true)]);
        };
        if list.is_empty() {
            return Ok(vec![page(Vec::new(), true, false)]);
        }
        let pages: Vec<_> = list.chunks(LIST_PAGE).collect();
        Ok(pages
            .iter()
            .enumerate()
            .map(|(i, c)| page(chunks_to_wire(c), i + 1 == pages.len(), false))
            .collect())
    }

    /// Answer the engine's chunk requests from packs. A chunk no listed
    /// pack holds is "missing": the engine sets the file aside until the
    /// next index batch.
    fn serve_reads(&mut self, out: &mut Vec<Frame>) -> Result<()> {
        while let Some(g) = self.reads.front() {
            let mut items = Vec::with_capacity(g.ids.len());
            for raw in &g.ids {
                let id = syncmax_types::ChunkId(hash32(raw, "chunk id")?);
                let data = self.read_chunk(&id)?;
                items.push(wire::ChunkData {
                    id: raw.clone(),
                    missing: data.is_none(),
                    data: data.unwrap_or_default(),
                });
            }
            let req = g.req;
            self.reads.pop_front();
            out.push(Frame::new(Kind::Chunks(Chunks { req, items })));
        }
        Ok(())
    }

    /// One chunk from the first pack that has it and opens cleanly.
    pub(crate) fn read_chunk(&self, id: &syncmax_types::ChunkId) -> Result<Option<Vec<u8>>> {
        for loc in self.cache.locations(id)? {
            let path = self.layout.pack(&loc.pack);
            let blob = match self.store.get_range(&path, loc.off, u64::from(loc.len)) {
                Ok(b) => b,
                Err(StoreError::NotFound(_)) => continue,
                Err(e) => return Err(e.into()),
            };
            match crate::pack::open_chunk(&self.key, &self.chunk_key, id, &blob) {
                Ok(data) => return Ok(Some(data)),
                Err(e) => {
                    eprintln!("syncmax: cloud: {path}: {e}; trying another copy");
                }
            }
        }
        Ok(None)
    }
}

/// The engine-side id of the cloud peer for `folder` on the store `name`.
pub fn peer_id(folder: &FolderId, name: &str) -> DeviceId {
    let mut h = blake3::Hasher::new_derive_key("syncmax 2026-12-16 cloud peer id v1");
    h.update(folder.as_bytes());
    h.update(name.as_bytes());
    DeviceId(*h.finalize().as_bytes())
}
