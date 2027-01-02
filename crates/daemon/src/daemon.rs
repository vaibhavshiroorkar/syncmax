//! The daemon. Tokio drives iroh; each folder's engine runs on its own
//! thread (`folder`). A link is one QUIC connection per (peer, folder),
//! opened with the folder id as its first frame. Once it is up, the dialer
//! also asks who else is in the folder (`members`, D61); a device learned
//! that way is linked without a restart.
//!
//! The caller holds the home lock for as long as `run` runs, and decides
//! when it stops: Ctrl-C for the CLI, the Quit menu for the app.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use syncmax_net::{Link, MEMBERS_ALPN, Node, PAIR_ALPN, SYNC_ALPN};
use syncmax_types::{DeviceId, FolderId};
use tokio::sync::{mpsc, oneshot};

use crate::cloud;
use crate::config::{Config, Home};
use crate::folder::{self, Ev, Gate, Spec};
use crate::opener::Opener;
use crate::rules::Conditions;
use crate::{Error, Result, members};

/// Reconnect delays: start short, double, cap low enough that a device
/// coming back is found within the 5 s target (ARCHITECTURE targets).
const BACKOFF_MIN: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(2);
const DIAL_TIMEOUT: Duration = Duration::from_secs(3);
/// How often a dial loop looks whether its paused folder was resumed.
const PAUSED_POLL: Duration = Duration::from_millis(200);
/// How long an exchange of member lists may take.
const MEMBERS_TIMEOUT: Duration = Duration::from_secs(10);
/// How often a dialer asks again over a link that stays up. Devices that
/// can be dialed are told of news at once; a phone has to ask.
const MEMBERS_EVERY: Duration = Duration::from_secs(10 * 60);
/// How long after a removal each start still tries to tell that device.
const TELL_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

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

type Job = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Folder senders by id, and which folders each peer shares.
struct Routes {
    home: Home,
    me: DeviceId,
    /// Work for [`run`] to spawn among the tasks it ends when it stops.
    jobs: mpsc::UnboundedSender<Job>,
    folders: HashMap<FolderId, Sender<Ev>>,
    gates: HashMap<FolderId, Arc<Gate>>,
    shared: Mutex<HashMap<DeviceId, Vec<FolderId>>>,
    /// The dial loops that run, so a device let in again gets one only.
    dialing: Mutex<HashSet<(DeviceId, FolderId)>>,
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
        if !self.shares(peer, &folder) {
            return None;
        }
        Some((folder, self.folders.get(&folder)?.clone()))
    }

    fn shares(&self, peer: &DeviceId, folder: &FolderId) -> bool {
        let shared = self.shared.lock().expect("shared lock");
        shared.get(peer).is_some_and(|f| f.contains(folder))
    }

    /// Stop sharing `folder` with `peer`: its links close, and its dial
    /// loop ends at its next turn.
    fn cut(&self, peer: DeviceId, folder: FolderId) {
        let mut shared = self.shared.lock().expect("shared lock");
        if let Some(f) = shared.get_mut(&peer) {
            f.retain(|f| *f != folder);
        }
        drop(shared);
        let _ = self.folders[&folder].send(Ev::Cut {
            peer,
            why: "taken out of the folder",
        });
    }

    /// True if the dial loop of `peer` must go on. Under the set's lock, so
    /// a device let in meanwhile keeps this loop or starts its own.
    fn keeps_dialing(&self, peer: DeviceId, folder: FolderId) -> bool {
        let mut dialing = self.dialing.lock().expect("dialing lock");
        let on = self.shares(&peer, &folder);
        if !on {
            dialing.remove(&(peer, folder));
        }
        on
    }

    fn spawn(&self, job: impl Future<Output = ()> + Send + 'static) {
        // An error only means that the daemon is stopping.
        let _ = self.jobs.send(Box::pin(job));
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
    for (id, name) in &cfg.names {
        // Only names: a bad id here must not stop the folder.
        if let Ok(id) = id.parse() {
            names.insert(id, name.clone());
        }
    }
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
    let (jobs, mut new_jobs) = mpsc::unbounded_channel();
    let routes = Arc::new(Routes {
        home: home.clone(),
        me,
        jobs,
        folders,
        gates,
        shared: Mutex::new(shared),
        dialing: Mutex::new(HashSet::new()),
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
        let ids = routes.shared.lock().expect("shared lock")[&peer].clone();
        for f in ids {
            if routes.folders.contains_key(&f) {
                start_dialing(&node, &routes, peer, addr, f);
            }
        }
    }

    tell_removed(&node, &routes, &cfg)?;

    if let Some(calls) = &opts.calls {
        *calls.lock().expect("folder calls lock") = by_conf_id;
    }
    if let Some(g) = &opts.gates {
        *g.lock().expect("folder gates lock") = gates_by_conf_id;
    }
    if let Some(ready) = opts.ready {
        let _ = ready.send(node.local_addrs());
    }
    let mut stop = std::pin::pin!(stop);
    loop {
        tokio::select! {
            () = &mut stop => break,
            Some(job) = new_jobs.recv() => {
                tasks.spawn(job);
            }
            // Take ended tasks off the set, which else only grows.
            Some(ended) = tasks.join_next() => {
                if let Err(e) = ended {
                    syncmax_types::log!("a daemon task failed", "{e}");
                }
            }
        }
    }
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
        let members = link.alpn == MEMBERS_ALPN;
        if link.alpn != SYNC_ALPN && !members {
            link.closer().close("not accepted");
            continue;
        }
        let Some((folder, tx)) = routes.route(&link.remote, &link.opening) else {
            if members && let Some(folder) = was_removed(&routes, &link) {
                routes.spawn(answer_members(node.clone(), routes.clone(), link, folder));
                continue;
            }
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
        if members {
            routes.spawn(answer_members(node.clone(), routes.clone(), link, folder));
            continue;
        }
        let link_no = routes.link_no.fetch_add(1, Ordering::Relaxed);
        tokio::spawn(serve(link, tx, link_no));
    }
}

/// Keep a link to `peer` for `folder`, unless a loop does that already.
fn start_dialing(
    node: &Node,
    routes: &Arc<Routes>,
    peer: DeviceId,
    addr: SocketAddr,
    folder: FolderId,
) {
    let mut dialing = routes.dialing.lock().expect("dialing lock");
    if dialing.insert((peer, folder)) {
        routes.spawn(dial_loop(node.clone(), routes.clone(), peer, addr, folder));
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
    while routes.keeps_dialing(peer, folder) {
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
                // On its own: a device that refuses this link may still have
                // to say that it took this one out.
                spawn_ask(&node, &routes, peer, addr, folder);
                let ask = async {
                    loop {
                        tokio::time::sleep(MEMBERS_EVERY).await;
                        ask_members(&node, &routes, peer, addr, folder).await;
                    }
                };
                tokio::select! {
                    () = serve(link, tx.clone(), link_no) => {}
                    () = ask => {}
                }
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

/// Swap member lists for `folder` with `peer` (D61). A failure is only
/// logged: an older version does not know the protocol, and syncs on.
async fn ask_members(
    node: &Node,
    routes: &Arc<Routes>,
    peer: DeviceId,
    addr: SocketAddr,
    folder: FolderId,
) {
    let swap = async {
        let mine = members::list(&routes.home.load()?, &folder.to_string(), peer);
        let mut link = node
            .dial(peer, addr, MEMBERS_ALPN, folder.as_bytes())
            .await?;
        link.send(&mine).await?;
        let theirs = link.reader.recv_max(members::MAX_LIST).await?;
        link.closer().close("done");
        Ok::<_, Error>(theirs)
    };
    match tokio::time::timeout(MEMBERS_TIMEOUT, swap).await {
        Ok(Ok(Some(list))) => take_members(node, routes, peer, folder, &list),
        Ok(Ok(None)) => {}
        Ok(Err(e)) => syncmax_types::log!(
            "a device did not say who else is in a folder",
            "{}: {e}",
            peer.short()
        ),
        Err(_) => syncmax_types::log!("asking who else is in a folder took too long"),
    }
}

fn spawn_ask(
    node: &Node,
    routes: &Arc<Routes>,
    peer: DeviceId,
    addr: SocketAddr,
    folder: FolderId,
) {
    let (node, r) = (node.clone(), routes.clone());
    routes.spawn(async move { ask_members(&node, &r, peer, addr, folder).await });
}

/// The folder a refused link asks about, if its device was taken out of it
/// (D62): then it may hear that, and nothing else.
fn was_removed(routes: &Routes, link: &Link) -> Option<FolderId> {
    let folder = FolderId::from_slice(&link.opening)?;
    match members::is_removed(&routes.home, &folder.to_string(), link.remote) {
        Ok(out) => out.then_some(folder),
        Err(e) => {
            syncmax_types::log!("could not look up a device", "{e}");
            None
        }
    }
}

/// Try to tell devices taken out lately, for those that do not dial here.
fn tell_removed(node: &Node, routes: &Arc<Routes>, cfg: &Config) -> Result<()> {
    let recent = folder::now() - TELL_FOR.as_nanos() as i64;
    for f in &cfg.folders {
        for (id, gone) in f.removed.iter().filter(|(_, g)| g.at > recent) {
            if let (Ok(peer), Some(addr)) = (id.parse(), gone.addr) {
                spawn_ask(node, routes, peer, addr, f.folder_id()?);
            }
        }
    }
    Ok(())
}

/// The other side of [`ask_members`], for a link that [`Routes::route`]
/// or [`was_removed`] let in.
async fn answer_members(node: Node, routes: Arc<Routes>, mut link: Link, folder: FolderId) {
    let swap = async {
        let theirs = link.reader.recv_max(members::MAX_LIST).await?;
        let mine = members::list(&routes.home.load()?, &folder.to_string(), link.remote);
        link.send(&mine).await?;
        // The asker closes once it has the list.
        link.closer().closed().await;
        Ok::<_, Error>(theirs)
    };
    match tokio::time::timeout(MEMBERS_TIMEOUT, swap).await {
        Ok(Ok(Some(list))) => take_members(&node, &routes, link.remote, folder, &list),
        Ok(Ok(None)) => {}
        Ok(Err(e)) => syncmax_types::log!(
            "a device did not say who else is in a folder",
            "{}: {e}",
            link.remote.short()
        ),
        Err(_) => syncmax_types::log!("telling who else is in a folder took too long"),
    }
}

/// Save what `from`'s list taught, link to the new devices, and pass the
/// news on.
fn take_members(node: &Node, routes: &Arc<Routes>, from: DeviceId, folder: FolderId, list: &[u8]) {
    let id = folder.to_string();
    let learned = match members::learn(&routes.home, routes.me, &id, from, list) {
        Ok(l) => l,
        Err(e) => {
            syncmax_types::log!("a list of devices was not taken", "{}: {e}", from.short());
            return;
        }
    };
    for peer in &learned.cut {
        syncmax_types::log!("a device was taken out of a folder", "{}", peer.short());
        routes.cut(*peer, folder);
    }
    for (peer, addr) in &learned.tell {
        spawn_ask(node, routes, *peer, *addr, folder);
    }
    let mut names = learned.names.clone();
    for j in &learned.joined {
        syncmax_types::log!(
            "a device joined a folder",
            "{} {}",
            j.name,
            j.device.short()
        );
        names.push((j.device, j.name.clone()));
        let mut shared = routes.shared.lock().expect("shared lock");
        shared.entry(j.device).or_default().push(folder);
    }
    if !names.is_empty() {
        let _ = routes.folders[&folder].send(Ev::Call(Box::new(move |e| {
            for (d, name) in names {
                e.set_device_name(d, name);
            }
        })));
    }
    for j in &learned.joined {
        if let Some(addr) = j.dial {
            start_dialing(node, routes, j.device, addr, folder);
        }
    }
    if !learned.joined.is_empty() || !learned.cut.is_empty() {
        tell_others(node, routes, from, folder, &learned);
    }
}

/// Tell the devices known before this news. The new ones are asked once
/// their links are up. A phone cannot be dialed: for a removal its link is
/// closed, and it asks as it connects again. Who joined can wait until it
/// asks by itself.
fn tell_others(
    node: &Node,
    routes: &Arc<Routes>,
    from: DeviceId,
    folder: FolderId,
    news: &members::Learned,
) {
    let cfg = match routes.home.load() {
        Ok(c) => c,
        Err(e) => {
            syncmax_types::log!("could not pass on who joined a folder", "{e}");
            return;
        }
    };
    let id = folder.to_string();
    for p in cfg.peers.iter().filter(|p| p.folders.contains(&id)) {
        let Ok(peer) = p.device_id() else {
            continue;
        };
        if peer == from || news.joined.iter().any(|j| j.device == peer) {
            continue;
        }
        match p.addr {
            Some(addr) => spawn_ask(node, routes, peer, addr, folder),
            None if !news.cut.is_empty() => {
                let _ = routes.folders[&folder].send(Ev::Cut {
                    peer,
                    why: "news of a removal",
                });
            }
            None => {}
        }
    }
}
