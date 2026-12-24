//! Per-folder status files the daemon writes and `syncmax status` (and the
//! bench adapter) read. A file, not a socket: it works without a control
//! channel, and the bench can poll it from Python.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use syncmax_engine::Status;
use syncmax_types::DeviceId;

use crate::Result;
use crate::config::{hex, write_atomic};
use crate::folder::{Spec, now};

#[derive(Debug, Serialize, Deserialize)]
pub struct PeerLine {
    pub device: String,
    pub connected: bool,
    pub caught_up: bool,
}

#[derive(Debug, Serialize, Deserialize)]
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

pub fn write(spec: &Spec, s: &Status, x: Extra) -> Result<()> {
    let peers = s
        .peers
        .iter()
        .map(|p| PeerLine {
            device: p.device.to_string(),
            connected: x.connected.contains(&p.device),
            caught_up: p.caught_up,
        })
        .collect();
    let out = FolderStatus {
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
    };
    let json = serde_json::to_vec_pretty(&out).expect("status serializes");
    write_atomic(&spec.status, &json)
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
