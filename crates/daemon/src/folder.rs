//! One thread per folder owns its engine. Network tasks and the file
//! watcher send it events; it answers frames, scans and polls.
//!
//! The engine is sans-IO and single-threaded, so a plain thread with a
//! channel is all it needs; no engine state is shared.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use syncmax_chunker::ChunkKey;
use syncmax_engine::{Config as EngineConfig, Engine, Error as EngineError, Frame};
use syncmax_fs::Fs;
use syncmax_index::Index;
use syncmax_net::Closer;
use syncmax_types::{DeviceId, FolderId, Mtime};
use tokio::sync::mpsc::UnboundedSender;

use crate::opener::Opener;
use crate::rules::{Conditions, Rules};
use crate::status;
use crate::{Error, Result};

/// Wait this long after the last file event before scanning, so a burst
/// of writes is one scan.
const SETTLE: Duration = Duration::from_millis(300);
/// Full scan this often even without events (missed events, network drives).
const RESCAN: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_millis(50);
/// Poll the engine this often though nothing happened. Only a net: a poll
/// answers the same until an event, a scan or a poll changes something,
/// and 20 polls a second were most of an idle phone's work (D50).
const IDLE_POLL: Duration = Duration::from_secs(1);
/// Look this often whether the folder is still there, so its page says so
/// soon after a drive is unplugged or back. Not at every tick: on Android
/// a look is several calls to the storage provider.
const FOLDER_CHECK: Duration = Duration::from_secs(5);
/// How often to see whether the status file has something new to say.
const STATUS_EVERY: Duration = Duration::from_millis(250);
/// Recount open conflicts at most this often while the index changes: the
/// count scans the files table, and a first sync changes it on every
/// status write.
const CONFLICTS_EVERY: Duration = Duration::from_secs(5);
/// How often kept versions are checked against the history settings
/// (D31); also once when the folder starts.
const PRUNE_EVERY: Duration = Duration::from_secs(3600);

pub enum Ev {
    /// A link for this folder is open. `link_no` tells this link from an older
    /// one to the same peer whose `Down` may still be on its way.
    Up {
        peer: DeviceId,
        link_no: u64,
        out: UnboundedSender<Vec<u8>>,
        /// None for a cloud store's link, which has no connection.
        closer: Option<Closer>,
    },
    Down {
        peer: DeviceId,
        link_no: u64,
    },
    /// Close the link to `peer` now, whichever it is.
    Cut {
        peer: DeviceId,
        why: &'static str,
    },
    Frame {
        peer: DeviceId,
        link_no: u64,
        data: Vec<u8>,
    },
    /// Something under the folder changed on disk.
    Changed,
    /// Run this on the folder's engine between polls: the app's history and
    /// conflict calls ([`crate::daemon::FolderCalls`]).
    Call(EngineCall),
    /// The same for a call that only reads, such as the open files list,
    /// which asks every second while files come in (D45): it does not
    /// recount conflicts or write the status again.
    Look(EngineLook),
    Stop,
}

/// Whether a folder may sync now (D25). The folder's thread, its dial
/// loops, the accept loop and its cloud threads all read it, so a pause,
/// or a network or power rule that stops being met (D29), stops every way
/// in and out within one tick.
#[derive(Debug, Default)]
pub struct Gate {
    /// The user's setting: auto sync is off.
    paused: AtomicBool,
    /// The folder's network and power rules on this device (D29).
    rules: Mutex<Rules>,
    /// What the device is on now, shared by every gate.
    conditions: Arc<Conditions>,
    /// "Sync now" runs on a paused or waiting folder; open while any is
    /// running.
    once: AtomicUsize,
    /// Someone waits for a status written from now on.
    status_wanted: AtomicBool,
}

impl Gate {
    pub fn new(paused: bool, rules: Rules, conditions: Arc<Conditions>) -> Self {
        Self {
            paused: AtomicBool::new(paused),
            rules: Mutex::new(rules),
            conditions,
            once: AtomicUsize::new(0),
            status_wanted: AtomicBool::new(false),
        }
    }

    /// Nothing may go in or out now.
    pub fn held(&self) -> bool {
        self.once.load(Ordering::SeqCst) == 0
            && (self.paused.load(Ordering::SeqCst) || self.conditions.blocks(self.rules()))
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }

    pub fn set_rules(&self, rules: Rules) {
        *self.rules.lock().expect("gate rules lock") = rules;
    }

    fn rules(&self) -> Rules {
        *self.rules.lock().expect("gate rules lock")
    }

    /// Why the gate is held, for a closed link's reason.
    fn why(&self) -> &'static str {
        if self.paused.load(Ordering::SeqCst) {
            "paused"
        } else {
            "waiting for its network and power rules"
        }
    }

    /// Open a paused or waiting folder for one sync; [`Gate::end_once`]
    /// closes it.
    pub fn begin_once(&self) {
        self.once.fetch_add(1, Ordering::SeqCst);
    }

    pub fn end_once(&self) {
        self.once.fetch_sub(1, Ordering::SeqCst);
    }

    /// Have the folder write its status soon, also if nothing changed, for
    /// a caller that needs to know how it stands now.
    pub fn want_status(&self) {
        self.status_wanted.store(true, Ordering::SeqCst);
    }

    /// A "sync now" is running.
    pub fn syncing_once(&self) -> bool {
        self.once.load(Ordering::SeqCst) > 0
    }
}

/// A folder's files, whatever kind of folder it is.
pub type FolderFs = Box<dyn Fs + Send>;

/// Work for a folder's thread, run on its engine ([`Ev::Call`]).
pub type EngineCall = Box<dyn FnOnce(&mut Engine<FolderFs>) + Send>;

/// Work that only reads ([`Ev::Look`]).
pub type EngineLook = Box<dyn FnOnce(&Engine<FolderFs>) + Send>;

pub struct Spec {
    pub device: DeviceId,
    pub folder: FolderId,
    pub name: String,
    /// A path, or a location only `opener` understands (a SAF tree URI).
    pub path: PathBuf,
    pub opener: Arc<dyn Opener>,
    pub index: PathBuf,
    pub status: PathBuf,
    pub chunk_key: ChunkKey,
    pub device_names: BTreeMap<DeviceId, String>,
}

pub fn now() -> Mtime {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after 1970");
    d.as_nanos() as Mtime
}

pub fn engine_config(spec: &Spec, windows_names: bool) -> EngineConfig {
    EngineConfig {
        device: spec.device,
        folder: spec.folder,
        chunk_key: spec.chunk_key.clone(),
        device_names: spec.device_names.clone(),
        windows_names,
    }
}

/// Open the folder's engine (the folder must have been created already).
/// Also returns the directory to watch, if the folder has one.
pub fn open(spec: &Spec) -> Result<(Engine<FolderFs>, Option<PathBuf>)> {
    let o = spec.opener.open(&spec.path)?;
    let ix = Index::open(&spec.index)?;
    let e = Engine::open(engine_config(spec, o.windows_names), o.fs, ix)?;
    Ok((e, o.watch))
}

/// Start syncing a folder for the first time: writes its marker, which
/// also creates the folder.
pub fn create(spec: &Spec) -> Result<()> {
    if let Some(dir) = spec.index.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let o = spec.opener.open(&spec.path)?;
    let ix = Index::open(&spec.index)?;
    Engine::create(engine_config(spec, o.windows_names), o.fs, ix)?;
    Ok(())
}

struct Peer {
    link_no: u64,
    out: UnboundedSender<Vec<u8>>,
    closer: Option<Closer>,
}

struct Worker {
    spec: Spec,
    engine: Engine<FolderFs>,
    gate: Arc<Gate>,
    /// The gate was closed at the last look.
    held: bool,
    peers: BTreeMap<DeviceId, Peer>,
    last_seen: BTreeMap<String, i64>,
    dirty: Option<Instant>,
    /// Something happened since the last poll, so it may answer differently.
    poll_due: bool,
    last_poll: Instant,
    last_scan: Instant,
    last_check: Instant,
    /// None: prune at the next look.
    last_prune: Option<Instant>,
    last_status: Instant,
    saver: status::Saver<(status::FolderStatus, bool)>,
    last_error: Option<String>,
    /// When a peer's frame last came in (0: never), so a run can tell a
    /// peer that still fetches from one that is done.
    last_frame_at: Mtime,
    /// A scan has ended without an error this run.
    scanned: bool,
    /// UDP bytes of links that closed, so totals survive reconnects.
    closed_bytes: (u64, u64),
    /// Open conflicts, with the local sequence and time they were counted
    /// at. None asks for a count at the next status write.
    conflicts: Option<(u64, u64, Instant)>,
}

/// Run the folder until `Stop` arrives or every sender is gone. While
/// `gate` is held the folder scans nothing, takes no link and sends
/// nothing; app calls (history, restore) still run.
pub fn run(spec: Spec, engine: Engine<FolderFs>, rx: Receiver<Ev>, gate: Arc<Gate>) -> Result<()> {
    let last_seen = std::fs::read(&spec.status)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<status::FolderStatus>(&bytes).ok())
        .filter(|s| s.folder == spec.folder.to_string() && s.device == spec.device.to_string())
        .map(|s| s.last_seen)
        .unwrap_or_default();
    let mut w = Worker {
        last_seen,
        saver: status::Saver::new(spec.status.clone()),
        spec,
        engine,
        held: gate.held(),
        gate,
        peers: BTreeMap::new(),
        dirty: Some(Instant::now()),
        poll_due: true,
        last_poll: Instant::now(),
        last_scan: Instant::now(),
        last_check: Instant::now(),
        last_prune: None,
        last_status: Instant::now() - STATUS_EVERY,
        last_error: None,
        last_frame_at: 0,
        scanned: false,
        closed_bytes: (0, 0),
        conflicts: None,
    };
    loop {
        let mut stop = false;
        match rx.recv_timeout(TICK) {
            Ok(ev) => stop |= w.event(ev)?,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => stop = true,
        }
        while let Ok(ev) = rx.try_recv() {
            stop |= w.event(ev)?;
        }
        if stop {
            // The last status must not show links that are about to close.
            let peers: Vec<DeviceId> = w.peers.keys().copied().collect();
            for p in peers {
                w.drop_peer(p, "stopping");
            }
            w.write_status(true)?;
            return Ok(());
        }
        w.follow_gate();
        w.work()?;
    }
}

impl Worker {
    /// Handle one event; true means stop.
    fn event(&mut self, ev: Ev) -> Result<bool> {
        self.poll_due = true;
        match ev {
            Ev::Up {
                peer,
                link_no,
                out,
                closer,
            } => {
                if self.held {
                    // Refused like a closed connection; the dialer retries.
                    if let Some(c) = closer {
                        c.close(self.gate.why());
                    }
                    return Ok(false);
                }
                if let Some(old) = self.peers.remove(&peer) {
                    self.retire(&old);
                }
                let frames = self.engine.connected(peer)?;
                self.last_seen.insert(peer.to_string(), now());
                self.peers.insert(
                    peer,
                    Peer {
                        link_no,
                        out,
                        closer,
                    },
                );
                self.send(peer, frames);
            }
            Ev::Down { peer, link_no } => {
                if self.peers.get(&peer).is_some_and(|p| p.link_no == link_no) {
                    self.drop_peer(peer, "link closed");
                }
            }
            Ev::Frame {
                peer,
                link_no,
                data,
            } => {
                if self.peers.get(&peer).is_some_and(|p| p.link_no == link_no) {
                    self.last_frame_at = now();
                    self.last_seen.insert(peer.to_string(), self.last_frame_at);
                    self.frame(peer, &data)?;
                }
            }
            Ev::Cut { peer, why } => self.drop_peer(peer, why),
            Ev::Changed => self.dirty = Some(Instant::now()),
            Ev::Call(f) => {
                f(&mut self.engine);
                // Show what the call changed (a conflict count) at once.
                self.conflicts = None;
                self.last_status = Instant::now() - STATUS_EVERY;
            }
            Ev::Look(f) => f(&self.engine),
            Ev::Stop => return Ok(true),
        }
        Ok(false)
    }

    /// Act on a change of the gate. A pause, or a rule that stops being
    /// met (D29), drops every link as a network loss does: the engine is
    /// between calls here, so no apply is cut short, and a half-fetched
    /// file stays a temp file (rules 1 and 2). A resume scans at once for
    /// what changed meanwhile.
    fn follow_gate(&mut self) {
        let held = self.gate.held();
        if held == self.held {
            return;
        }
        self.held = held;
        self.poll_due = true;
        if held {
            let peers: Vec<DeviceId> = self.peers.keys().copied().collect();
            let why = self.gate.why();
            for p in peers {
                self.drop_peer(p, why);
            }
        } else {
            self.dirty = Some(Instant::now() - SETTLE);
        }
        self.last_status = Instant::now() - STATUS_EVERY;
    }

    fn retire(&mut self, p: &Peer) {
        let Some(c) = &p.closer else { return };
        let (tx, rx) = c.udp_bytes();
        self.closed_bytes.0 += tx;
        self.closed_bytes.1 += rx;
        c.close("replaced");
    }

    fn drop_peer(&mut self, peer: DeviceId, why: &str) {
        if let Some(p) = self.peers.remove(&peer) {
            self.retire(&p);
            if let Some(c) = &p.closer {
                c.close(why);
            }
        }
        self.engine.disconnected(peer);
    }

    fn frame(&mut self, peer: DeviceId, data: &[u8]) -> Result<()> {
        let frame = match Frame::from_bytes(data) {
            Ok(f) => f,
            Err(e) => {
                syncmax_types::log!(
                    "undecodable frame; dropping the link",
                    "{}: {e}",
                    peer.short()
                );
                self.drop_peer(peer, "bad frame");
                return Ok(());
            }
        };
        match self.engine.handle(peer, frame, now()) {
            Ok(replies) => self.send(peer, replies),
            Err(EngineError::Peer(e)) => {
                syncmax_types::log!(
                    "a device broke the protocol; dropping the link",
                    "{}: {e}",
                    peer.short()
                );
                self.drop_peer(peer, "protocol error");
            }
            Err(e) => self.soft_error(e)?,
        }
        Ok(())
    }

    /// File-system errors (a file locked by another program, say) are
    /// logged and retried at the next scan. Index errors stop the daemon.
    fn soft_error(&mut self, e: EngineError) -> Result<()> {
        match e {
            EngineError::Io(io) => {
                let msg = format!("{}: {io}; retrying after the next scan", self.spec.name);
                syncmax_types::log!(
                    "a folder hit a file error; retrying after the next scan",
                    "{msg}"
                );
                self.last_error = Some(msg);
                self.dirty.get_or_insert_with(Instant::now);
                Ok(())
            }
            other => Err(other.into()),
        }
    }

    fn send(&mut self, peer: DeviceId, frames: Vec<Frame>) {
        let Some(p) = self.peers.get(&peer) else {
            return;
        };
        let mut gone = false;
        for f in frames {
            gone |= p.out.send(f.to_bytes()).is_err();
        }
        if gone {
            self.drop_peer(peer, "writer gone");
        }
    }

    fn work(&mut self) -> Result<()> {
        // Local only, so it runs while the folder is paused too.
        if self.last_prune.is_none_or(|t| t.elapsed() >= PRUNE_EVERY) {
            self.last_prune = Some(Instant::now());
            if let Err(e) = self.engine.prune_history(now()) {
                self.soft_error(e)?;
            }
        }
        if self.held {
            return self.tell_status();
        }
        let due = self.dirty.is_some_and(|t| t.elapsed() >= SETTLE)
            || self.last_scan.elapsed() >= RESCAN
            || self.engine.wants_scan();
        if due {
            self.dirty = None;
            self.poll_due = true;
            self.last_scan = Instant::now();
            // A scan starts with the same look.
            self.last_check = Instant::now();
            match self.engine.scan(now()) {
                Ok(_) => self.scanned = true,
                Err(e) => self.soft_error(e)?,
            }
        }
        if self.last_check.elapsed() >= FOLDER_CHECK {
            self.last_check = Instant::now();
            self.poll_due = true;
            if let Err(e) = self.engine.check_folder() {
                self.soft_error(e)?;
            }
        }
        if self.poll_due || self.last_poll.elapsed() >= IDLE_POLL {
            self.poll()?;
        }
        self.tell_status()
    }

    fn poll(&mut self) -> Result<()> {
        self.last_poll = Instant::now();
        let before = self.engine.index().changes();
        match self.engine.poll(now()) {
            Ok(out) => {
                // What it did may give the next one something to do.
                self.poll_due = !out.is_empty() || self.engine.index().changes() != before;
                let mut by_peer: BTreeMap<DeviceId, Vec<Frame>> = BTreeMap::new();
                for (peer, f) in out {
                    by_peer.entry(peer).or_default().push(f);
                }
                for (peer, frames) in by_peer {
                    self.send(peer, frames);
                }
            }
            Err(e) => self.soft_error(e)?,
        }
        Ok(())
    }

    fn tell_status(&mut self) -> Result<()> {
        let wanted = self.gate.status_wanted.swap(false, Ordering::SeqCst);
        if wanted || self.last_status.elapsed() >= STATUS_EVERY {
            self.write_status(wanted)?;
        }
        Ok(())
    }

    /// Write the status if it says something new, or anyway if `force`.
    fn write_status(&mut self, force: bool) -> Result<()> {
        self.last_status = Instant::now();
        let s = self.engine.status()?;
        let (mut tx, mut rx) = self.closed_bytes;
        for c in self.peers.values().filter_map(|p| p.closer.as_ref()) {
            let (t, r) = c.udp_bytes();
            tx += t;
            rx += r;
        }
        let connected: BTreeSet<DeviceId> = self.peers.keys().copied().collect();
        let conflicts = match self.conflicts {
            Some((seq, n, at)) if seq == s.local_seq || at.elapsed() < CONFLICTS_EVERY => n,
            _ => {
                let n = self.engine.conflicts()?.len() as u64;
                self.conflicts = Some((s.local_seq, n, Instant::now()));
                n
            }
        };
        let line = status::folder_status(
            &self.spec,
            &s,
            status::Extra {
                connected,
                last_seen: self.last_seen.clone(),
                bytes: (tx, rx),
                last_error: self.last_error.clone(),
                conflicts,
                paused: self.held,
                last_frame_at: self.last_frame_at,
                scanned: self.scanned,
            },
        );
        self.saver.save(line.key(), &line, force)
    }
}

/// True for paths the engine owns (`.syncmax/...`): their changes are not
/// user edits and need no scan.
pub fn is_internal(root: &std::path::Path, p: &std::path::Path) -> bool {
    p.strip_prefix(root)
        .ok()
        .and_then(|r| r.components().next())
        .is_some_and(|c| c.as_os_str() == ".syncmax")
}

impl From<EngineError> for Error {
    fn from(e: EngineError) -> Self {
        Error::Engine(e.to_string())
    }
}
