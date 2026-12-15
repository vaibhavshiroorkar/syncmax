//! What a cloud peer is configured with: its folder and store, and D18's
//! time bounds.

use std::collections::BTreeSet;

use syncmax_crypto::FolderKey;
use syncmax_types::{DeviceId, FolderId};

const NS_HOUR: i64 = 3600 * 1_000_000_000;
const NS_DAY: i64 = 24 * NS_HOUR;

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
    /// Write a snapshot after this many segments (log compaction).
    pub snap_every: u64,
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
            snap_every: 64,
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
