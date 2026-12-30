//! What the UI shows for each folder: its config joined with the latest
//! status file the daemon wrote.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use syncmax_daemon::config::Home;
use syncmax_daemon::folder::Gate;
use syncmax_daemon::rules::Conditions;
use syncmax_daemon::status::{self, FolderStatus};

use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerView {
    pub id: String,
    pub name: String,
    pub connected: bool,
    /// Unix nanoseconds, or zero before the first contact.
    pub last_seen: i64,
    /// Every local version has been sent to this peer.
    pub caught_up: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderView {
    pub id: String,
    pub name: String,
    /// A path, or a SAF tree URI on Android.
    pub location: String,
    /// Changes whenever a file here comes, goes or changes, as of the last
    /// status; empty before the first. Only good for comparing.
    pub state: String,
    /// The daemon has written status for this folder at least once.
    pub has_status: bool,
    /// Nothing to send, apply or fetch.
    pub idle: bool,
    /// Remote changes not applied yet.
    pub needs: u64,
    pub in_flight: u32,
    /// Paths held back (names a target OS cannot store), with the reason.
    pub held: Vec<String>,
    /// Destructive changes waiting for approval (mass-change guard).
    pub guard_waiting: Option<u64>,
    /// Why the folder stopped (its marker is gone), if it did.
    pub stopped: Option<String>,
    pub last_error: Option<String>,
    /// When the status was written, nanoseconds since 1970 (0 if never).
    pub updated_at: i64,
    /// Open conflicts, as of the last status.
    pub conflicts: u64,
    /// The devices this folder is shared with.
    pub peers: Vec<PeerView>,
    /// Auto sync is off on this device (D25); from the config, so it shows
    /// while the daemon is stopped too.
    pub paused: bool,
    /// Network and power rules on this device (D29), from the config.
    pub rules: syncmax_daemon::rules::Rules,
    /// What the rules wait for now; empty when the folder may sync.
    pub waiting: Vec<syncmax_daemon::rules::Wait>,
    pub direction: crate::Direction,
    pub not_applied: u64,
    pub not_sent: u64,
    /// What this device leaves out (D28); from the index, so it shows
    /// while the daemon is stopped too.
    pub ignore: crate::IgnoreSettings,
    /// Items the last scan left out, as of the last status.
    pub ignored: u64,
    /// Changes from other devices to ignored paths, not applied.
    pub ignored_incoming: u64,
    /// How much history this device keeps (D31), and what it keeps now:
    /// versions and their bytes. From the index, so they show while the
    /// daemon is stopped too.
    pub history: crate::HistorySettings,
    pub history_versions: u64,
    pub history_bytes: u64,
    /// A "sync now" runs on this paused folder.
    pub syncing_once: bool,
    /// No device had sent anything for a while at the last status.
    pub quiet: bool,
}

impl FolderView {
    /// A number that differs when anything in this view does, so a screen
    /// can tell whether to draw again. Over the debug text, so a field
    /// added later counts by itself.
    pub fn mark(&self) -> u64 {
        let mut h = std::hash::DefaultHasher::new();
        format!("{self:?}").hash(&mut h);
        h.finish()
    }
}

/// `gates` are the running daemon's (empty while it is stopped).
pub(crate) fn folders(
    home: &Home,
    gates: &HashMap<String, Arc<Gate>>,
    conditions: &Conditions,
) -> Result<Vec<FolderView>> {
    let cfg = home.load()?;
    let mut by_id: HashMap<String, FolderStatus> = status::read_all(&home.status_dir())?
        .into_iter()
        .map(|s| (s.folder.clone(), s))
        .collect();
    cfg.folders
        .iter()
        .map(|f| {
            let s = by_id.remove(&f.id);
            let line = |peer: &str| {
                s.as_ref()
                    .and_then(|s| s.peers.iter().find(|p| p.device == peer))
                    .map_or((false, false), |p| (p.connected, p.caught_up))
            };
            let peers = cfg
                .peers
                .iter()
                .filter(|p| p.folders.contains(&f.id))
                .map(|p| {
                    let (connected, caught_up) = line(&p.id);
                    PeerView {
                        id: p.id.clone(),
                        name: p.name.clone(),
                        connected: gates.contains_key(&f.id) && connected,
                        last_seen: s
                            .as_ref()
                            .and_then(|s| s.last_seen.get(&p.id))
                            .copied()
                            .unwrap_or_default(),
                        caught_up,
                    }
                })
                .collect();
            let (direction, not_applied, not_sent) =
                syncmax_index::Index::direction_status(&home.index_path(&f.id))
                    .map_err(syncmax_daemon::Error::Db)?;
            let ignore = syncmax_index::Index::ignore_settings_at(&home.index_path(&f.id))
                .map_err(syncmax_daemon::Error::Db)?;
            let (history, history_versions, history_bytes) =
                syncmax_index::Index::history_status_at(&home.index_path(&f.id))
                    .map_err(syncmax_daemon::Error::Db)?;
            Ok(FolderView {
                history,
                history_versions,
                history_bytes,
                direction,
                not_applied,
                not_sent,
                ignore,
                ignored: s.as_ref().map_or(0, |s| s.ignored),
                ignored_incoming: s.as_ref().map_or(0, |s| s.ignored_incoming),
                id: f.id.clone(),
                name: f.name.clone(),
                location: f.path.to_string_lossy().into_owned(),
                state: s
                    .as_ref()
                    .map_or_else(String::new, |s| s.state_hash.clone()),
                has_status: s.is_some(),
                idle: s.as_ref().is_some_and(|s| s.idle),
                needs: s.as_ref().map_or(0, |s| s.needs),
                in_flight: s.as_ref().map_or(0, |s| s.in_flight as u32),
                held: s.as_ref().map_or_else(Vec::new, |s| {
                    s.held
                        .iter()
                        .map(|(p, why)| format!("{p}: {why}"))
                        .collect()
                }),
                guard_waiting: s.as_ref().and_then(|s| s.guard_waiting),
                stopped: s.as_ref().and_then(|s| s.stopped.clone()),
                last_error: s.as_ref().and_then(|s| s.last_error.clone()),
                updated_at: s.as_ref().map_or(0, |s| s.updated_at),
                conflicts: s.as_ref().map_or(0, |s| s.conflicts),
                peers,
                paused: f.paused,
                rules: f.rules(),
                waiting: conditions.waits(f.rules()),
                syncing_once: gates.get(&f.id).is_some_and(|g| g.syncing_once()),
                quiet: s.as_ref().is_some_and(|s| s.is_quiet()),
            })
        })
        .collect()
}
