//! One thread per (folder, cloud store). It owns that store's
//! `CloudPeer`, which the folder's engine sees as one more peer: frames go
//! through the folder thread's event channel like a network link's. Store
//! calls block, so they run here and never stall the engine (M3 step 8).

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rand::SeedableRng;
use rand::rngs::StdRng;
use serde::{Deserialize, Serialize};
use syncmax_crypto::DeviceKey;
use syncmax_engine::Frame;
use syncmax_store::{
    Cache, CloudConfig, CloudPeer, CloudStatus, Error as CloudError, Store, Timing,
};
use syncmax_types::{DeviceId, FolderId};
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::config::{CloudConf, Config, Home, PeerConf};
use crate::folder::{Ev, Gate, now};
use crate::status::Saver;
use crate::{Error, Result};

const TICK: Duration = Duration::from_millis(50);
const STATUS_EVERY: Duration = Duration::from_secs(1);
/// After a link error (a bad frame, a broken log), wait this long before
/// connecting again.
const RETRY: Duration = Duration::from_secs(30);

pub struct CloudSpec {
    pub folder: FolderId,
    pub folder_name: String,
    pub store_name: String,
    pub status: PathBuf,
}

/// What `syncmax status` shows for one folder's cloud store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloudLine {
    pub folder: String,
    pub name: String,
    pub store: String,
    pub connected: bool,
    pub uploading: bool,
    pub caught_up: bool,
    pub last_refresh: Option<i64>,
    pub last_error: Option<String>,
    pub segments_written: u64,
    pub packs_written: u64,
    pub packs_deleted: u64,
    pub snapshots_written: u64,
    /// Compare with the folder's `local_seq`: equal (and not uploading)
    /// means every change is in the store.
    pub committed_upto: u64,
    pub updated_at: i64,
}

struct Link {
    no: u64,
    rx: UnboundedReceiver<Vec<u8>>,
}

struct Worker {
    spec: CloudSpec,
    peer: CloudPeer,
    vid: DeviceId,
    ev: Sender<Ev>,
    gate: Arc<Gate>,
    link: Option<Link>,
    links: u64,
    retry_at: Instant,
    last_status: Instant,
    saver: Saver<CloudLine>,
    last_error: Option<String>,
}

/// Run until `stop` is set or the folder thread is gone. While `gate` is
/// held (the folder is paused, D25) the store sees no call.
pub fn run(
    spec: CloudSpec,
    peer: CloudPeer,
    ev: Sender<Ev>,
    gate: Arc<Gate>,
    stop: Arc<AtomicBool>,
) -> Result<()> {
    let vid = peer.peer_id();
    let mut w = Worker {
        saver: Saver::new(spec.status.clone()),
        spec,
        peer,
        vid,
        ev,
        gate,
        link: None,
        links: 0,
        retry_at: Instant::now(),
        last_status: Instant::now() - STATUS_EVERY,
        last_error: None,
    };
    let r = w.run(&stop);
    w.disconnect();
    w.write_status(true)?;
    r
}

impl Worker {
    fn run(&mut self, stop: &AtomicBool) -> Result<()> {
        while !stop.load(Ordering::Relaxed) {
            if self.gate.held() {
                // As a stop: an upload cut short is redone on the next link.
                if self.link.is_some() {
                    self.disconnect();
                }
                self.idle()?;
                continue;
            }
            if self.link.is_none() && Instant::now() >= self.retry_at && !self.connect()? {
                return Ok(());
            }
            if self.link.is_some() {
                match self.step() {
                    Ok(true) => {}
                    Ok(false) => return Ok(()),
                    Err(CloudError::Db(e)) => {
                        return Err(Error::Config(format!(
                            "{} cloud {}: cache: {e}",
                            self.spec.folder_name, self.spec.store_name
                        )));
                    }
                    // The folder thread dropped the link as it paused.
                    Err(_) if self.gate.held() => self.disconnect(),
                    Err(e) => self.link_failed(&e.to_string()),
                }
            }
            self.idle()?;
        }
        Ok(())
    }

    /// Write status when due, then wait one tick.
    fn idle(&mut self) -> Result<()> {
        if self.last_status.elapsed() >= STATUS_EVERY {
            self.write_status(false)?;
        }
        std::thread::sleep(TICK);
        Ok(())
    }

    /// Open a link to the engine. False if the folder thread is gone.
    fn connect(&mut self) -> Result<bool> {
        let hello = self
            .peer
            .connected()
            .map_err(|e| Error::Config(format!("cloud {}: {e}", self.spec.store_name)))?;
        let (tx, rx) = unbounded_channel();
        self.links += 1;
        let no = self.links;
        let up = Ev::Up {
            peer: self.vid,
            link_no: no,
            out: tx,
            closer: None,
        };
        if self.ev.send(up).is_err() {
            return Ok(false);
        }
        self.link = Some(Link { no, rx });
        Ok(self.send(vec![hello]))
    }

    /// Frames from the engine, then the peer's own work. Ok(false) if the
    /// folder thread is gone.
    fn step(&mut self) -> std::result::Result<bool, CloudError> {
        let link = self.link.as_mut().expect("link");
        let mut out = Vec::new();
        loop {
            match link.rx.try_recv() {
                Ok(data) => {
                    let frame = Frame::from_bytes(&data).map_err(|e| {
                        CloudError::Engine(syncmax_engine::BadMessage(e.to_string()))
                    })?;
                    out.extend(self.peer.handle(frame)?);
                }
                Err(TryRecvError::Empty) => break,
                // The folder thread dropped this link (a protocol error).
                Err(TryRecvError::Disconnected) => {
                    return Err(CloudError::Config("the engine closed the link".into()));
                }
            }
        }
        out.extend(self.peer.work(now())?);
        Ok(self.send(out))
    }

    fn send(&mut self, frames: Vec<Frame>) -> bool {
        let Some(link) = &self.link else {
            return true;
        };
        for f in frames {
            let ev = Ev::Frame {
                peer: self.vid,
                link_no: link.no,
                data: f.to_bytes(),
            };
            if self.ev.send(ev).is_err() {
                return false;
            }
        }
        true
    }

    fn link_failed(&mut self, why: &str) {
        let msg = format!(
            "{} cloud {}: {why}; trying again in {} s",
            self.spec.folder_name,
            self.spec.store_name,
            RETRY.as_secs()
        );
        syncmax_types::log!("cloud: an error; trying again later", "{msg}");
        self.last_error = Some(msg);
        self.disconnect();
        self.retry_at = Instant::now() + RETRY;
    }

    fn disconnect(&mut self) {
        if let Some(link) = self.link.take() {
            let _ = self.ev.send(Ev::Down {
                peer: self.vid,
                link_no: link.no,
            });
        }
        self.peer.disconnected();
    }

    /// Write the status if it says something new, or anyway if `force`.
    fn write_status(&mut self, force: bool) -> Result<()> {
        self.last_status = Instant::now();
        let s: CloudStatus = self.peer.status();
        let line = CloudLine {
            folder: self.spec.folder.to_string(),
            name: self.spec.folder_name.clone(),
            store: self.spec.store_name.clone(),
            connected: self.link.is_some(),
            uploading: s.uploading,
            caught_up: s.caught_up,
            last_refresh: s.last_refresh,
            last_error: s.last_error.or_else(|| self.last_error.clone()),
            segments_written: s.segments_written,
            packs_written: s.packs_written,
            packs_deleted: s.packs_deleted,
            snapshots_written: s.snapshots_written,
            committed_upto: s.committed_upto,
            updated_at: now(),
        };
        // Its time alone is not news.
        let key = CloudLine {
            updated_at: 0,
            ..line.clone()
        };
        self.saver.save(key, &line, force)
    }
}

/// The devices whose logs a folder's cloud peer reads: this one and every
/// peer the folder is shared with.
pub fn members(me: DeviceId, peers: impl IntoIterator<Item = DeviceId>) -> BTreeSet<DeviceId> {
    let mut m: BTreeSet<DeviceId> = peers.into_iter().collect();
    m.insert(me);
    m
}

/// Start a thread for every (cloud store, folder) pair in the config.
/// `folders` holds the senders of the folder threads that opened. Each
/// thread opens its store, cache and peer itself: OpenDAL's runtime must
/// be built and dropped outside the daemon's async runtime. An open that
/// fails stops the start, as a folder that fails to open does.
pub fn start(
    home: &Home,
    cfg: &Config,
    key: &DeviceKey,
    folders: &HashMap<FolderId, Sender<Ev>>,
    gates: &HashMap<FolderId, Arc<Gate>>,
    stop: &Arc<AtomicBool>,
) -> Result<Vec<(String, JoinHandle<Result<()>>)>> {
    let mut threads = Vec::new();
    for c in &cfg.clouds {
        for fid in &c.folders {
            let f = cfg
                .folders
                .iter()
                .find(|f| &f.id == fid)
                .ok_or_else(|| Error::Config(format!("cloud {}: no folder {fid}", c.name)))?;
            let folder = f.folder_id()?;
            let Some(tx) = folders.get(&folder) else {
                continue;
            };
            let peers = cfg
                .peers
                .iter()
                .filter(|p| p.folders.contains(fid))
                .map(PeerConf::device_id)
                .collect::<Result<Vec<_>>>()?;
            let open = Open {
                conf: c.clone(),
                options: c.resolved_options()?,
                cache: home.cloud_cache_path(&c.name, fid),
                cloud: CloudConfig {
                    folder,
                    folder_key: f.folder_key()?,
                    store_name: c.name.clone(),
                    members: members(key.id(), peers),
                    timing: Timing::default(),
                    gc: c.gc,
                    unsafe_gc: false,
                },
                key: DeviceKey::from_bytes(&key.to_bytes()),
            };
            let spec = CloudSpec {
                folder,
                folder_name: f.name.clone(),
                store_name: c.name.clone(),
                status: home.cloud_status_path(&c.name, fid),
            };
            let name = format!("{} cloud {}", f.name, c.name);
            let (tx, stop) = (tx.clone(), stop.clone());
            let gate = gates.get(&folder).cloned().unwrap_or_default();
            let (opened_tx, opened_rx) = std::sync::mpsc::channel();
            let thread = std::thread::spawn(move || match open.peer() {
                Ok(Some(peer)) => {
                    let _ = opened_tx.send(Ok(()));
                    run(spec, peer, tx, gate, stop)
                }
                Ok(None) => {
                    let _ = opened_tx.send(Ok(()));
                    Ok(())
                }
                Err(e) => {
                    let _ = opened_tx.send(Err(e.to_string()));
                    Ok(())
                }
            });
            opened_rx
                .recv()
                .map_err(|_| Error::Cloud(format!("{name}: thread died while opening")))?
                .map_err(|e| Error::Cloud(format!("{name}: {e}")))?;
            threads.push((name, thread));
        }
    }
    Ok(threads)
}

/// Everything a cloud thread needs to open its peer.
struct Open {
    conf: CloudConf,
    options: Vec<(String, String)>,
    cache: PathBuf,
    cloud: CloudConfig,
    key: DeviceKey,
}

impl Open {
    /// The peer, or None if this build has no cloud stores.
    fn peer(self) -> Result<Option<CloudPeer>> {
        let Some(store) = open_store(&self.conf, self.options)? else {
            return Ok(None);
        };
        if let Some(dir) = self.cache.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let cache = Cache::open(&self.cache)
            .map_err(|e| Error::Cloud(format!("{}: {e}", self.cache.display())))?;
        let peer = CloudPeer::new(self.cloud, self.key, store, cache, StdRng::from_os_rng())
            .map_err(|e| Error::Cloud(e.to_string()))?;
        Ok(Some(peer))
    }
}

#[cfg(feature = "cloud")]
fn open_store(c: &CloudConf, options: Vec<(String, String)>) -> Result<Option<Box<dyn Store>>> {
    let s = syncmax_store::dal::OpenDalStore::new(&c.scheme, options)
        .map_err(|e| Error::Cloud(e.to_string()))?;
    Ok(Some(Box::new(s)))
}

/// A build without OpenDAL (the app, for now) skips cloud stores.
#[cfg(not(feature = "cloud"))]
fn open_store(c: &CloudConf, _options: Vec<(String, String)>) -> Result<Option<Box<dyn Store>>> {
    syncmax_types::log!(
        "cloud: this build has no cloud stores; skipping",
        "{}",
        c.name
    );
    Ok(None)
}
