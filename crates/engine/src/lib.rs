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

use std::collections::BTreeMap;

use syncmax_chunker::ChunkKey;
use syncmax_fs::Fs;
use syncmax_index::Index;
use syncmax_types::{DeviceId, Entry, FolderId, Mtime};

pub mod wire;

pub use wire::{BadMessage, Frame};

/// Thirty days in nanoseconds: default history retention (rule 2).
pub const DEFAULT_RETENTION: Mtime = 30 * 24 * 3600 * 1_000_000_000;

#[derive(Clone)]
pub struct Config {
    pub device: DeviceId,
    pub folder: FolderId,
    pub chunk_key: ChunkKey,
    /// Names people read, for conflict copies. Unknown devices show a short id.
    pub device_names: BTreeMap<DeviceId, String>,
    /// Hold back names Windows cannot store (rule 7).
    pub windows_names: bool,
    pub retention: Mtime,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("index: {0}")]
    Db(#[from] syncmax_index::DbError),
    #[error("file system: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Peer(#[from] BadMessage),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What a scan recorded.
#[derive(Debug, Default)]
pub struct ScanReport {
    /// New local versions, tombstones included.
    pub changed: Vec<Entry>,
    /// True if the folder is missing and the scan did nothing (rule 6).
    pub stopped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerStatus {
    pub device: DeviceId,
    /// Their index is read up to their latest announced sequence.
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
    /// Hash over every entry: equal on devices that agree.
    pub state_hash: [u8; 32],
    pub peers: Vec<PeerStatus>,
    /// Nothing to send, apply or fetch.
    pub idle: bool,
}

pub struct Engine<F: Fs> {
    cfg: Config,
    fs: F,
    ix: Index,
}

impl<F: Fs> Engine<F> {
    /// Start syncing a new folder: writes the folder marker.
    pub fn create(cfg: Config, fs: F, ix: Index) -> Result<Self> {
        fs.write_marker(&cfg.folder.to_string())?;
        Self::open(cfg, fs, ix)
    }

    /// Open an existing folder after a start or a crash.
    pub fn open(cfg: Config, fs: F, ix: Index) -> Result<Self> {
        Ok(Self { cfg, fs, ix })
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn index(&self) -> &Index {
        &self.ix
    }

    pub fn fs(&self) -> &F {
        &self.fs
    }

    pub fn scan(&mut self, _now: Mtime) -> Result<ScanReport> {
        Ok(ScanReport::default())
    }

    /// A connection to `peer` opened: returns the frames to send first.
    pub fn connected(&mut self, _peer: DeviceId) -> Result<Vec<Frame>> {
        Ok(Vec::new())
    }

    pub fn disconnected(&mut self, _peer: DeviceId) {}

    /// A frame from `peer`: returns the frames to send back to it.
    pub fn handle(&mut self, _peer: DeviceId, _frame: Frame, _now: Mtime) -> Result<Vec<Frame>> {
        Ok(Vec::new())
    }

    /// Do pending work: announce changes, apply needs, request chunks.
    pub fn poll(&mut self, _now: Mtime) -> Result<Vec<(DeviceId, Frame)>> {
        Ok(Vec::new())
    }

    /// Let the changes the mass-change guard held back go ahead.
    pub fn approve_guard(&mut self) {}

    pub fn status(&self) -> Result<Status> {
        Ok(Status {
            local_seq: self.ix.local_seq()?,
            needs: self.ix.need_count()?,
            in_flight: 0,
            held: Vec::new(),
            guard_waiting: None,
            stopped: None,
            state_hash: [0; 32],
            peers: Vec::new(),
            idle: true,
        })
    }
}
