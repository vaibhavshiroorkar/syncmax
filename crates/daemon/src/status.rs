//! Per-folder status files the daemon writes and `syncmax status` (and the
//! bench adapter) read. A file, not a socket: it works without a control
//! channel, and the bench can poll it from Python.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use syncmax_engine::Status;
use syncmax_types::DeviceId;

use crate::Result;
use crate::config::{hex, write_atomic};
use crate::folder::{Spec, now};

/// Write a status again after this long though nothing in it changed, so
/// its time and byte counts do not get old.
const REFRESH: Duration = Duration::from_secs(30);

/// A device that has sent no frame for this long has what it asked for:
/// one that still fetches asks for more chunks.
pub const QUIET: Duration = Duration::from_millis(1500);

/// Writes a status file when there is something new to say (D50). Each
/// write is forced to the disk, so writing the same 4 times a second kept
/// an idle phone's storage busy. `K` is what counts as new.
pub struct Saver<K> {
    path: PathBuf,
    last: Option<(K, Instant)>,
}

impl<K: PartialEq> Saver<K> {
    pub fn new(path: PathBuf) -> Self {
        Self { path, last: None }
    }

    pub fn save(&mut self, key: K, line: &impl Serialize, force: bool) -> Result<()> {
        let same = |(k, at): &(K, Instant)| *k == key && at.elapsed() < REFRESH;
        if !force && self.last.as_ref().is_some_and(same) {
            return Ok(());
        }
        let json = serde_json::to_vec_pretty(line).expect("status serializes");
        write_atomic(&self.path, &json)?;
        self.last = Some((key, Instant::now()));
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeerLine {
    pub device: String,
    pub connected: bool,
    pub caught_up: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FolderStatus {
    pub device: String,
    pub folder: String,
    pub name: String,
    pub path: String,
    pub local_seq: u64,
    pub needs: u64,
    #[serde(default)]
    pub not_applied: u64,
    #[serde(default)]
    pub not_sent: u64,
    /// Items the last scan left out (D28). Absent in files from before 0.3.
    #[serde(default)]
    pub ignored: u64,
    /// Changes from other devices to ignored paths, not applied.
    #[serde(default)]
    pub ignored_incoming: u64,
    pub in_flight: usize,
    /// Nothing to send, apply or fetch.
    pub idle: bool,
    /// Equal on devices whose indexes agree.
    pub state_hash: String,
    pub held: Vec<(String, String)>,
    pub guard_waiting: Option<u64>,
    pub stopped: Option<String>,
    pub peers: Vec<PeerLine>,
    /// Last link or incoming frame per device, in Unix nanoseconds.
    #[serde(default)]
    pub last_seen: BTreeMap<String, i64>,
    /// Open conflicts (rule 4). Absent in files from before 0.3.
    #[serde(default)]
    pub conflicts: u64,
    /// The folder's gate is held now: nothing goes in or out. Paused by
    /// the user (D25) or waiting for a network or power rule (D29); the
    /// config says which. Absent in files from before 0.3.
    #[serde(default)]
    pub paused: bool,
    /// When a peer's frame last came in, nanoseconds since 1970; 0 if
    /// none this run. Absent in files from before 0.3.
    #[serde(default)]
    pub last_frame_at: i64,
    /// This run has scanned the folder. Until then `stopped`, `idle` and
    /// `guard_waiting` say nothing yet. Absent in files from before 0.3.
    #[serde(default)]
    pub scanned: bool,
    /// iroh's UDP byte counters over every link this run, headers included.
    pub udp_tx: u64,
    pub udp_rx: u64,
    pub last_error: Option<String>,
    pub updated_at: i64,
}

impl FolderStatus {
    /// No frame came in for [`QUIET`] before this was written.
    pub fn is_quiet(&self) -> bool {
        self.updated_at - self.last_frame_at >= QUIET.as_nanos() as i64
    }

    /// What makes this status worth writing: all of it but the time and
    /// the bytes, which a silent link moves too. And whether it is quiet,
    /// which only passing time changes and readers wait for.
    pub fn key(&self) -> (Self, bool) {
        let bare = Self {
            updated_at: 0,
            udp_tx: 0,
            udp_rx: 0,
            ..self.clone()
        };
        (bare, self.is_quiet())
    }
}

/// What the folder thread knows beyond the engine's status.
pub struct Extra {
    pub last_seen: BTreeMap<String, i64>,
    pub connected: BTreeSet<DeviceId>,
    /// UDP bytes (sent, received) over every link this run.
    pub bytes: (u64, u64),
    pub last_error: Option<String>,
    pub conflicts: u64,
    pub paused: bool,
    pub last_frame_at: i64,
    pub scanned: bool,
}

pub fn folder_status(spec: &Spec, s: &Status, x: Extra) -> FolderStatus {
    let peers = s
        .peers
        .iter()
        .map(|p| PeerLine {
            device: p.device.to_string(),
            connected: x.connected.contains(&p.device),
            caught_up: p.caught_up,
        })
        .collect();
    FolderStatus {
        device: spec.device.to_string(),
        folder: spec.folder.to_string(),
        name: spec.name.clone(),
        path: spec.path.display().to_string(),
        local_seq: s.local_seq,
        needs: s.needs,
        not_applied: s.not_applied,
        not_sent: s.not_sent,
        ignored: s.ignored,
        ignored_incoming: s.ignored_incoming,
        in_flight: s.in_flight,
        idle: s.idle,
        state_hash: hex(&s.state_hash),
        held: s.held.clone(),
        guard_waiting: s.guard_waiting,
        stopped: s.stopped.clone(),
        peers,
        last_seen: x.last_seen,
        conflicts: x.conflicts,
        paused: x.paused,
        last_frame_at: x.last_frame_at,
        scanned: x.scanned,
        udp_tx: x.bytes.0,
        udp_rx: x.bytes.1,
        last_error: x.last_error,
        updated_at: now(),
    }
}

/// Every cloud store's status line, from `<status>/cloud/`.
pub fn read_clouds(dir: &Path) -> Result<Vec<crate::cloud::CloudLine>> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir.join("cloud")) else {
        return Ok(out);
    };
    for e in entries {
        let p = e?.path();
        if p.extension().is_some_and(|x| x == "json") {
            let text = std::fs::read_to_string(&p)?;
            out.push(
                serde_json::from_str(&text)
                    .map_err(|e| crate::Error::Config(format!("{}: {e}", p.display())))?,
            );
        }
    }
    Ok(out)
}

pub fn read_all(dir: &Path) -> Result<Vec<FolderStatus>> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    for e in entries {
        let p = e?.path();
        if p.extension().is_some_and(|x| x == "json") {
            let text = std::fs::read_to_string(&p)?;
            out.push(
                serde_json::from_str(&text)
                    .map_err(|e| crate::Error::Config(format!("{}: {e}", p.display())))?,
            );
        }
    }
    Ok(out)
}
