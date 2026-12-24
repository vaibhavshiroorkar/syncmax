//! The daemon. Tokio drives iroh; each folder's engine runs on its own
//! thread (`folder`). A link is one QUIC connection per (peer, folder),
//! opened with the folder id as its first frame.
//!
//! The caller holds the home lock for as long as `run` runs, and decides
//! when it stops: Ctrl-C for the CLI, the Quit menu for the app.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use syncmax_net::{Link, Node, PAIR_ALPN, SYNC_ALPN};
use syncmax_types::{DeviceId, FolderId};
use tokio::sync::{mpsc, oneshot};

use crate::cloud;
use crate::config::{Config, Home};
use crate::folder::{self, Ev, Gate, Spec};
use crate::opener::Opener;
use crate::rules::Conditions;
use crate::{Error, Result};

/// Reconnect delays: start short, double, cap low enough that a device
/// coming back is found within the 5 s target (ARCHITECTURE targets).
const BACKOFF_MIN: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(2);
const DIAL_TIMEOUT: Duration = Duration::from_secs(3);
/// How often a dial loop looks whether its paused folder was resumed.
const PAUSED_POLL: Duration = Duration::from_millis(200);

/// Where pairing links go while the daemon runs. The app puts a sender
/// here while it shows a pairing code; with none set, pairing is refused.
pub type PairInbox = Arc<Mutex<Option<mpsc::UnboundedSender<Link>>>>;

/// The running daemon's folder threads, by folder id (as in the config),
/// so the app can run calls on a folder's engine ([`Ev::Call`]). Filled
/// once every folder runs, emptied before they stop.
pub type FolderCalls = Arc<Mutex<HashMap<String, Sender<Ev>>>>;

/// The running daemon's folder gates, by folder id (as in the config), so
/// the app can pause, resume or sync a folder once without a restart
/// (D25). Filled once every folder runs, emptied before they stop.
pub type FolderGates = Arc<Mutex<HashMap<String, Arc<Gate>>>>;

pub struct RunOptions {
    pub opener: Arc<dyn Opener>,
    pub pair_inbox: PairInbox,
    /// Where to publish the folder threads; None if nobody calls in (CLI).
    pub calls: Option<FolderCalls>,
    /// Where to publish the folder gates; None if nobody changes them
    /// while the daemon runs (CLI).
    pub gates: Option<FolderGates>,
    /// What the device is on now, for the folders' network and power
    /// rules (D29). Whoever runs the daemon keeps it current.
    pub conditions: Arc<Conditions>,
    /// Told the bound socket addresses once the node listens.
    pub ready: Option<oneshot::Sender<Vec<SocketAddr>>>,
}

/// Folder senders by id, and which folders each peer shares.
struct Routes {
    folders: HashMap<FolderId, Sender<Ev>>,
    gates: HashMap<FolderId, Arc<Gate>>,
    shared: HashMap<DeviceId, Vec<FolderId>>,
    link_no: AtomicU64,
    pair_inbox: PairInbox,
}

impl Routes {
    /// The folder is paused now (D25).
    fn held(&self, folder: &FolderId) -> bool {
        self.gates.get(folder).is_some_and(|g| g.held())
    }

    fn route(&self, peer: &DeviceId, opening: &[u8]) -> Option<(FolderId, Sender<Ev>)> {
        let folder = FolderId::from_slice(opening)?;
        if !self.shared.get(peer)?.contains(&folder) {
            return None;
        }
        Some((folder, self.folders.get(&folder)?.clone()))
    }
}

/// Build a folder's spec from the config.
pub fn spec(
    home: &Home,
    cfg: &Config,
    me: DeviceId,
    i: usize,
    opener: Arc<dyn Opener>,
) -> Result<Spec> {
    let f = &cfg.folders[i];
    let mut names = BTreeMap::new();
    names.insert(me, cfg.name.clone());
    for p in &cfg.peers {
        names.insert(p.device_id()?, p.name.clone());
    }
    let folder = f.folder_id()?;
    for c in cfg.clouds.iter().filter(|c| c.folders.contains(&f.id)) {
        let id = syncmax_store::peer_id(&folder, &c.name);
        names.insert(id, format!("cloud {}", c.name));
    }
    Ok(Spec {
        device: me,
        folder,
        name: f.name.clone(),
        path: f.path.clone(),
        opener,
        index: home.index_path(&f.id),
        status: home.status_dir().join(format!("{}.json", f.id)),
        chunk_key: f.folder_key()?.chunk_key(),
        device_names: names,
    })
}

pub async fn run(home: &Home, opts: RunOptions, stop: impl Future<Output = ()>) -> Result<()> {
    let cfg = home.load()?;
    let key = home.key()?;
    let me = key.id();
    let node = Node::bind(&key, cfg.listen).await?;
    syncmax_types::log!(
        "listening",
        "{} ({}) on {:?}",
        me,
        cfg.name,
        node.local_addrs()
    );

    let mut threads = Vec::new();
    let mut folders = HashMap::new();
    let mut by_conf_id = HashMap::new();
    let mut gates = HashMap::new();
    let mut gates_by_conf_id = HashMap::new();
    let mut watchers = Vec::new();
    for i in 0..cfg.folders.len() {
        let spec = spec(home, &cfg, me, i, opts.opener.clone())?;
        let (tx, rx) = std::sync::mpsc::channel();
        let id = spec.folder;
        let name = spec.name.clone();
        let f = &cfg.folders[i];
        let gate = Arc::new(Gate::new(f.paused, f.rules(), opts.conditions.clone()));
        let folder_gate = gate.clone();
        // The engine holds open temp files, which are not Send, so it is
        // opened on its own thread; the thread reports what to watch.
        let (opened_tx, opened_rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || match folder::open(&spec) {
            Ok((engine, watch_dir)) => {
                let _ = opened_tx.send(Ok(watch_dir));
                folder::run(spec, engine, rx, folder_gate)
            }
            Err(e) => {
                let _ = opened_tx.send(Err(e.to_string()));
                Ok(())
            }
        });
        let watch_dir = opened_rx
            .recv()
            .map_err(|_| Error::Engine(format!("folder {name}: thread died while opening")))?
            .map_err(|e| Error::Engine(format!("folder {name}: {e}")))?;
        if let Some(dir) = watch_dir {
            // Most often the folder is missing (an unplugged drive). It
            // stops by itself (rule 6), and must not stop the others.
            match watch(dir, tx.clone()) {
                Ok(w) => watchers.push(w),
                Err(e) => syncmax_types::log!(
                    "cannot watch a folder; relying on regular scans",
                    "{name}: {e}"
                ),
            }
        }
        by_conf_id.insert(cfg.folders[i].id.clone(), tx.clone());
        gates_by_conf_id.insert(cfg.folders[i].id.clone(), gate.clone());
        gates.insert(id, gate);
        folders.insert(id, tx);
        threads.push((name, thread));
    }
    let mut shared = HashMap::new();
    for p in &cfg.peers {
        let ids = p
            .folders
            .iter()
            .map(|f| {
                f.parse()
                    .map_err(|_| Error::Config(format!("bad folder id {f}")))
            })
            .collect::<Result<Vec<FolderId>>>()?;
        shared.insert(p.device_id()?, ids);
    }
    let cloud_stop = Arc::new(AtomicBool::new(false));
    let clouds = cloud::start(home, &cfg, &key, &folders, &gates, &cloud_stop)?;
    let routes = Arc::new(Routes {
        folders,
        gates,
        shared,
        link_no: AtomicU64::new(0),
        pair_inbox: opts.pair_inbox,
    });

    // Every long-lived task, so stopping can end them: a dial loop would
    // otherwise redial a closed node forever and keep its socket bound,
    // and an app that restarts the daemon in-process could not bind again.
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(accept_loop(node.clone(), routes.clone()));
    for p in cfg.peers.iter().filter(|p| p.dial) {
        let Some(addr) = p.addr else { continue };
        let peer = p.device_id()?;
        for f in &routes.shared[&peer] {
            if routes.folders.contains_key(f) {
                tasks.spawn(dial_loop(node.clone(), routes.clone(), peer, addr, *f));
            }
        }
    }

    if let Some(calls) = &opts.calls {
        *calls.lock().expect("folder calls lock") = by_conf_id;
    }
    if let Some(g) = &opts.gates {
        *g.lock().expect("folder gates lock") = gates_by_conf_id;
    }
    if let Some(ready) = opts.ready {
        let _ = ready.send(node.local_addrs());
    }
    stop.await;
    syncmax_types::log!("stopping");
    cloud_stop.store(true, Ordering::Relaxed);
    let mut failed = None;
    for (name, t) in clouds {
        match t.join() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => failed = Some(format!("{name}: {e}")),
            Err(_) => failed = Some(format!("{name}: thread panicked")),
        }
    }
    if let Some(calls) = &opts.calls {
        calls.lock().expect("folder calls lock").clear();
    }
    if let Some(g) = &opts.gates {
        g.lock().expect("folder gates lock").clear();
    }
    for tx in routes.folders.values() {
        let _ = tx.send(Ev::Stop);
    }
    for (name, t) in threads {
        match t.join() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => failed = Some(format!("folder {name}: {e}")),
            Err(_) => failed = Some(format!("folder {name}: thread panicked")),
        }
    }
    drop(watchers);
    tasks.shutdown().await;
    node.close().await;
    match failed {
        Some(e) => Err(Error::Engine(e)),
        None => Ok(()),
    }
}

fn watch(root: PathBuf, tx: Sender<Ev>) -> Result<notify::RecommendedWatcher> {
    let r = root.clone();
    let mut w = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| match ev {
        Ok(ev) => {
            if ev.paths.iter().any(|p| !folder::is_internal(&r, p)) {
                let _ = tx.send(Ev::Changed);
            }
        }
        // An overflow or watcher error: scan to be safe.
        Err(e) => {
            syncmax_types::log!("the file watcher reported an error; scanning", "{e}");
            let _ = tx.send(Ev::Changed);
        }
    })
    .map_err(|e| Error::Config(format!("watch {}: {e}", root.display())))?;
    w.watch(&root, RecursiveMode::Recursive)
        .map_err(|e| Error::Config(format!("watch {}: {e}", root.display())))?;
    Ok(w)
}

async fn accept_loop(node: Node, routes: Arc<Routes>) {
    while let Some(r) = node.accept().await {
        let link = match r {
            Ok(l) => l,
            Err(e) => {
                syncmax_types::log!("an incoming connection failed", "{e}");
                continue;
            }
        };
        if link.alpn == PAIR_ALPN {
            let inbox = routes.pair_inbox.lock().expect("pair inbox lock");
            match inbox.as_ref() {
                Some(tx) => {
                    if let Err(e) = tx.send(link) {
                        e.0.closer().close("not pairing now");
                    }
                }
                None => link.closer().close("not pairing now"),
            }
            continue;
        }
        if link.alpn != SYNC_ALPN {
            link.closer().close("not accepted");
            continue;
        }
        let Some((folder, tx)) = routes.route(&link.remote, &link.opening) else {
            syncmax_types::log!(
                "refused a device not paired for that folder",
                "{}",
                link.remote.short()
            );
            link.closer().close("unknown device or folder");
            continue;
        };
        if routes.held(&folder) {
            link.closer().close("paused");
            continue;
        }
        let link_no = routes.link_no.fetch_add(1, Ordering::Relaxed);
        tokio::spawn(serve(link, tx, link_no));
    }
}

async fn dial_loop(
    node: Node,
    routes: Arc<Routes>,
    peer: DeviceId,
    addr: SocketAddr,
    folder: FolderId,
) {
    let tx = routes.folders[&folder].clone();
    let mut backoff = BACKOFF_MIN;
    // Log the first failure of each outage, not every retry.
    let mut quiet = false;
    loop {
        if routes.held(&folder) {
            tokio::time::sleep(PAUSED_POLL).await;
            backoff = BACKOFF_MIN;
            continue;
        }
        let dialed = tokio::time::timeout(
            DIAL_TIMEOUT,
            node.dial(peer, addr, SYNC_ALPN, folder.as_bytes()),
        )
        .await;
        let failure = match dialed {
            Ok(Ok(link)) => {
                backoff = BACKOFF_MIN;
                quiet = false;
                let link_no = routes.link_no.fetch_add(1, Ordering::Relaxed);
                serve(link, tx.clone(), link_no).await;
                None
            }
            Ok(Err(e)) => Some(e.to_string()),
            Err(_) => Some(format!("no answer within {DIAL_TIMEOUT:?}")),
        };
        if let Some(why) = failure.filter(|_| !quiet) {
            syncmax_types::log!(
                "cannot reach a device; retrying",
                "{} at {addr} ({why})",
                peer.short()
            );
            quiet = true;
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

/// Pump one link until it closes: frames in go to the folder thread,
/// frames the folder thread queues go out.
async fn serve(link: Link, tx: Sender<Ev>, link_no: u64) {
    let peer = link.remote;
    let (mut writer, mut reader, closer) = link.split();
    let (out, mut queued) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    if tx
        .send(Ev::Up {
            peer,
            link_no,
            out,
            closer: Some(closer.clone()),
        })
        .is_err()
    {
        return;
    }
    let write = tokio::spawn(async move {
        while let Some(f) = queued.recv().await {
            if let Err(e) = writer.send(&f).await {
                syncmax_types::log!("sending to a device failed", "{}: {e}", peer.short());
                break;
            }
        }
        let _ = writer.finish();
    });
    loop {
        match reader.recv().await {
            Ok(Some(data)) => {
                if tx
                    .send(Ev::Frame {
                        peer,
                        link_no,
                        data,
                    })
                    .is_err()
                {
                    break;
                }
            }
            Ok(None) => break,
            Err(e) => {
                syncmax_types::log!("a link closed", "{}: {e}", peer.short());
                break;
            }
        }
    }
    let _ = tx.send(Ev::Down { peer, link_no });
    closer.close("done");
    write.abort();
}
