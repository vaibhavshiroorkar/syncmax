//! The sync engine for one folder on one device.
//!
//! Sans-IO: the engine takes frames from peers and returns frames to send;
//! it never touches a socket. Files go through [`syncmax_fs::Fs`], state
//! through [`syncmax_index::Index`]. The daemon drives it with the real file
//! system and iroh; the simulator with `MemFs` and message queues.
//!
//! A remote version waits in the `needs` table and is decided only when the
//! executor applies it, against the local entry of that moment (plan,
//! choice 3), so a local edit scanned in between is never overwritten.

mod apply;
pub mod decide;
mod direction;
mod exchange;
mod fetch;
mod folders;
mod history;
pub mod ignore;
mod moves;
mod remove;
mod resolve;
mod scan;
pub mod wire;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::io;

use syncmax_chunker::ChunkKey;
use syncmax_fs::Fs;
use syncmax_index::Index;
use syncmax_types::{DeviceId, Entry, FolderId, Mtime};

pub use ignore::{DEFAULT_PATTERNS, IgnoreSettings, Ignores};
pub use moves::Moved;
pub use remove::RemovalStatus;
pub use resolve::{Conflict, Keep};
pub use syncmax_index::{
    ActivityQuery, ActivityRow, DEFAULT_KEEP_DAYS, Direction, HistorySettings, Presence,
};
use wire::Kind;
pub use wire::{BadMessage, Frame};

/// A version kept for less than this is never pruned for the size limit,
/// so what just changed can always be undone (D31).
pub const MIN_KEEP: Mtime = 24 * 3600 * 1_000_000_000;

#[derive(Clone)]
pub struct Config {
    pub device: DeviceId,
    pub folder: FolderId,
    pub chunk_key: ChunkKey,
    /// Names people read, for conflict copies. Unknown devices show a short id.
    pub device_names: BTreeMap<DeviceId, String>,
    /// Hold back names Windows cannot store (rule 7).
    pub windows_names: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("index: {0}")]
    Db(#[from] syncmax_index::DbError),
    #[error("file system: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Peer(#[from] BadMessage),
    /// A user action (restore, resolve) that cannot run safely now; the
    /// message says why, for the person who asked.
    #[error("{0}")]
    Refused(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What a scan recorded.
#[derive(Debug, Default)]
pub struct ScanReport {
    /// New local versions, tombstones included: they go out to peers.
    pub changed: Vec<Entry>,
    /// Local changes kept on this device and not sent (receive only).
    pub kept_here: Vec<Entry>,
    /// True if the folder is missing and the scan did nothing (rule 6).
    pub stopped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerStatus {
    pub device: DeviceId,
    /// Every local version has been sent to this peer.
    pub caught_up: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub local_seq: u64,
    pub needs: u64,
    /// Files being assembled from chunks right now.
    pub in_flight: usize,
    /// Paths held back, with the reason (rule 7 and unsafe names).
    pub held: Vec<(String, String)>,
    /// Destructive changes waiting for approval (rule 5).
    pub guard_waiting: Option<u64>,
    /// Why the folder stopped, if it did (rule 6).
    pub stopped: Option<String>,
    /// An apply found a local change the scanner has not seen yet.
    pub rescan: bool,
    /// Hash over every entry: equal on devices that agree.
    pub state_hash: [u8; 32],
    /// Changes from other devices this device does not apply now: send
    /// only skips them, receive only waits while other devices settle a
    /// conflict between them.
    pub not_applied: u64,
    /// Changes made here and kept here, not sent (receive only).
    pub not_sent: u64,
    /// Files and directories the last scan left out by the ignore
    /// patterns (D28). A directory counts once, whatever it holds.
    pub ignored: u64,
    /// Changes from other devices to paths ignored here, not applied.
    pub ignored_incoming: u64,
    pub peers: Vec<PeerStatus>,
    /// Nothing to send, apply or fetch.
    pub idle: bool,
}

/// What the mass-change guard holds back (rule 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guarded {
    /// Files that would be deleted here.
    pub deletes: u64,
    /// Files whose content would be replaced here.
    pub edits: u64,
    /// The first of them, deletes first, each with whether it would go.
    pub files: Vec<(String, bool)>,
}

/// What the status says from the index alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Summary {
    local_seq: u64,
    /// Without the versions held for ignored paths (D28).
    needs: u64,
    held: u64,
    private: u64,
    ignored_needs: u64,
    state_hash: [u8; 32],
}

pub struct Engine<F: Fs> {
    cfg: Config,
    direction: Direction,
    ignores: Ignores,
    /// How much history this device keeps (D31).
    history: HistorySettings,
    /// What the last scan left out, for the status.
    ignored: u64,
    fs: F,
    ix: Index,
    peers: BTreeMap<DeviceId, exchange::Peer>,
    fetch: fetch::Fetch,
    held: BTreeMap<String, String>,
    guard_approved: u64,
    guard_waiting: Option<u64>,
    stopped: Option<String>,
    rescan: bool,
    /// Empty directories that were to go and could not yet (D57).
    undropped: BTreeSet<String>,
    /// Needs with something in the way here, and the local sequence then.
    blocked: BTreeSet<String>,
    blocked_at: u64,
    /// Files being removed from this device only (D47).
    removal: Option<remove::Removal>,
    /// Removals started, for their ids.
    removals: u64,
    /// The last summary, with [`Index::changes`] at that moment. It reads
    /// every file of the index, and the daemon asks 4 times a second (D50).
    summary: Cell<Option<(u64, Summary)>>,
}

impl<F: Fs> Engine<F> {
    /// Start syncing a new folder: writes the folder marker.
    pub fn create(cfg: Config, fs: F, ix: Index) -> Result<Self> {
        fs.write_marker(&cfg.folder.to_string())?;
        Self::open(cfg, fs, ix)
    }

    /// Open an existing folder after a start or a crash.
    pub fn open(cfg: Config, fs: F, ix: Index) -> Result<Self> {
        match fs.clear_tmp() {
            // A missing folder shows up as stopped at the first scan.
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        Ok(Self {
            direction: ix.direction()?,
            ignores: Ignores::new(ix.ignore_settings()?).map_err(Error::Refused)?,
            history: ix.history_settings()?,
            ignored: 0,
            cfg,
            fs,
            ix,
            peers: BTreeMap::new(),
            fetch: fetch::Fetch::default(),
            held: BTreeMap::new(),
            guard_approved: 0,
            guard_waiting: None,
            stopped: None,
            rescan: false,
            undropped: BTreeSet::new(),
            blocked: BTreeSet::new(),
            blocked_at: 0,
            removal: None,
            removals: 0,
            summary: Cell::new(None),
        })
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// How much of an incoming file is here, in percent; None while it is
    /// not being fetched.
    pub fn fetched_percent(&self, path: &str) -> Option<u8> {
        self.fetch.percent(path)
    }

    pub fn index(&self) -> &Index {
        &self.ix
    }

    pub fn fs(&self) -> &F {
        &self.fs
    }

    /// A device joined the folder while it runs (D61).
    pub fn set_device_name(&mut self, d: DeviceId, name: String) {
        self.cfg.device_names.insert(d, name);
    }

    /// The name people know a device by, or its short id.
    pub fn device_name(&self, d: &DeviceId) -> String {
        self.cfg
            .device_names
            .get(d)
            .cloned()
            .unwrap_or_else(|| d.short())
    }

    /// Rule 6: no marker, no sync. Records why in the status.
    fn marker_ok(&mut self) -> Result<bool> {
        let ok = match self.fs.marker_matches(&self.cfg.folder.to_string()) {
            Ok(ok) => ok,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
        self.stopped = (!ok).then(|| {
            "folder or its .syncmax/folder-id marker is missing; nothing is synced until it is back"
                .to_string()
        });
        Ok(ok)
    }

    /// Look whether the folder is there, for the status. The engine reads
    /// the marker itself before it changes anything; a folder with nothing
    /// to do needs this to show that its drive is gone, or back.
    pub fn check_folder(&mut self) -> Result<()> {
        self.marker_ok().map(drop)
    }

    /// The disk does not match the index somewhere: scan soon.
    pub fn wants_scan(&self) -> bool {
        self.rescan
    }

    /// A connection to `peer` opened: returns the frames to send first.
    pub fn connected(&mut self, peer: DeviceId) -> Result<Vec<Frame>> {
        self.disconnected(peer);
        self.peers.insert(peer, exchange::Peer::default());
        Ok(vec![self.hello_for(&peer)?])
    }

    /// The connection to `peer` closed. Work waiting on it is dropped; it
    /// starts again from the needs table when the peer is back.
    pub fn disconnected(&mut self, peer: DeviceId) {
        self.peers.remove(&peer);
        self.no_answer_from(&peer);
        for job in self.fetch.drop_peer(&peer) {
            drop(job.file);
            if let Err(e) = self.remove_temp(&job.temp) {
                // Left for the start-up clean-up of .syncmax/tmp.
                syncmax_types::log!("could not remove a temp file", "{}: {e}", job.temp);
            }
        }
    }

    /// A frame from `peer`: returns the frames to send back to it. An
    /// `Error::Peer` means the peer misbehaved: drop the connection.
    pub fn handle(&mut self, peer: DeviceId, frame: Frame, now: Mtime) -> Result<Vec<Frame>> {
        let r = self.handle_inner(peer, frame, now);
        self.contain(r)
    }

    /// A file-system error while the folder is gone (an unplugged drive) is
    /// not a failure: stop the folder and drop work in flight (rule 6). Any
    /// other error goes to the caller.
    fn contain<T: Default>(&mut self, r: Result<T>) -> Result<T> {
        match r {
            Err(Error::Io(e)) => {
                if self.marker_ok()? {
                    return Err(Error::Io(e));
                }
                let paths: Vec<String> = self.fetch.jobs.keys().cloned().collect();
                for p in paths {
                    if let Some(job) = self.fetch.take_job(&p) {
                        syncmax_types::log!("folder missing; dropped a transfer", "{p}: {e}");
                        drop(job.file);
                    }
                }
                Ok(T::default())
            }
            other => other,
        }
    }

    fn handle_inner(&mut self, peer: DeviceId, frame: Frame, _now: Mtime) -> Result<Vec<Frame>> {
        if !self.peers.contains_key(&peer) {
            return Err(BadMessage("frame from a peer that is not connected".into()).into());
        }
        match frame.kind {
            Some(Kind::Hello(h)) => self.on_hello(peer, h).map(|()| Vec::new()),
            Some(Kind::Index(b)) => self.on_index(peer, b).map(|()| Vec::new()),
            Some(Kind::GetList(g)) => self.serve_list(g),
            Some(Kind::List(p)) => self.on_list(peer, p).map(|()| Vec::new()),
            Some(Kind::GetChunks(g)) => self.serve_chunks(g),
            Some(Kind::Chunks(c)) => self.on_chunks(peer, c).map(|()| Vec::new()),
            Some(Kind::AskHeld(a)) => self.answer_held(a),
            Some(Kind::Held(a)) => self.on_held(peer, a).map(|()| Vec::new()),
            None => Err(BadMessage("empty frame".into()).into()),
        }
    }

    /// Do pending work: announce changes, apply needs, request chunks.
    pub fn poll(&mut self, now: Mtime) -> Result<Vec<(DeviceId, Frame)>> {
        let mut out = Vec::new();
        self.announce(&mut out)?;
        self.request_lists(&mut out)?;
        self.unsent_asks(&mut out);
        let applied = self.apply(now);
        self.contain(applied)?;
        self.announce(&mut out)?;
        let online: BTreeSet<DeviceId> = self
            .peers
            .iter()
            .filter(|(_, p)| p.sent.is_some())
            .map(|(d, _)| *d)
            .collect();
        out.extend(self.fetch.requests(&online));
        Ok(out)
    }

    /// True if `peer` is connected as far as the engine knows.
    pub fn has_peer(&self, peer: &DeviceId) -> bool {
        self.peers.contains_key(peer)
    }

    /// Transfers in flight and connected peers, for diagnostics.
    pub fn describe(&self) -> String {
        let peers: Vec<String> = self
            .peers
            .iter()
            .map(|(d, p)| format!("{} sent={:?}", d.short(), p.sent))
            .collect();
        format!("{}; peers [{}]", self.fetch.describe(), peers.join(", "))
    }

    /// The first `limit` changes the mass-change guard holds back, or None
    /// if it holds back none.
    pub fn guarded(&self, limit: u32) -> Result<Option<Guarded>> {
        if self.guard_waiting.is_none() {
            return Ok(None);
        }
        let total = self.ix.needs_touching_live(self.applies_deletes())?;
        let edits = self.ix.needs_touching_live(false)?;
        Ok(Some(Guarded {
            deletes: total - edits,
            edits,
            files: self
                .ix
                .list_needs_touching_live(self.applies_deletes(), limit)?,
        }))
    }

    /// Let the changes the mass-change guard holds back go ahead: as many
    /// as the user saw. If many more came in since, the guard asks again.
    /// Returns false if it holds back none. Lasts until a restart.
    pub fn approve_guard(&mut self, seen: u64) -> bool {
        let Some(n) = self.guard_waiting.take() else {
            return false;
        };
        self.guard_approved = self.guard_approved.max(seen.min(n));
        true
    }

    fn summary(&self) -> Result<Summary> {
        let at = self.ix.changes();
        match self.summary.get() {
            Some((seen, s)) if seen == at => {
                debug_assert_eq!(s, self.summarize()?, "the index changed unnoticed");
                Ok(s)
            }
            _ => {
                let s = self.summarize()?;
                self.summary.set(Some((at, s)));
                Ok(s)
            }
        }
    }

    fn summarize(&self) -> Result<Summary> {
        let mut h = blake3::Hasher::new();
        self.ix.for_each_file(|r| {
            h.update(r.entry.path.as_bytes());
            h.update(&[0, u8::from(r.entry.deleted)]);
            h.update(&r.entry.list_hash);
            for (d, c) in r.entry.version.pairs() {
                h.update(d.as_bytes());
                h.update(&c.to_le_bytes());
            }
        })?;
        Ok(Summary {
            local_seq: self.ix.local_seq()?,
            needs: self.ix.need_count()?,
            held: self.ix.held_count()?,
            private: self.ix.private_count()?,
            ignored_needs: self.ix.ignored_need_count()?,
            state_hash: *h.finalize().as_bytes(),
        })
    }

    pub fn status(&self) -> Result<Status> {
        let ix = self.summary()?;
        let local_seq = ix.local_seq;
        let not_applied = if self.direction == Direction::SendOnly {
            ix.needs
        } else {
            ix.held
        };
        let needs = ix.needs - not_applied;
        let peers: Vec<PeerStatus> = self
            .peers
            .iter()
            .map(|(d, p)| PeerStatus {
                device: *d,
                caught_up: p.sent == Some(local_seq),
            })
            .collect();
        let quiet_peers = self
            .peers
            .values()
            .all(|p| p.sent == Some(local_seq) && p.lists_wanted.is_empty());
        Ok(Status {
            local_seq,
            needs,
            in_flight: self.fetch.jobs.len(),
            held: self
                .held
                .iter()
                .map(|(p, w)| (p.clone(), w.clone()))
                .collect(),
            guard_waiting: self.guard_waiting,
            stopped: self.stopped.clone(),
            rescan: self.rescan,
            state_hash: ix.state_hash,
            not_applied,
            not_sent: ix.private,
            ignored: self.ignored,
            ignored_incoming: ix.ignored_needs,
            peers,
            idle: needs == 0 && !self.fetch.busy() && quiet_peers && !self.rescan,
        })
    }
}
