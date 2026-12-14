//! `syncmax run`: the daemon. Tokio drives iroh; each folder's engine runs
//! on its own thread (`folder`). A link is one QUIC connection per (peer,
//! folder), opened with the folder id as its first frame.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use syncmax_net::{Link, Node, SYNC_ALPN};
use syncmax_types::{DeviceId, FolderId};
use tokio::io::AsyncReadExt;

use crate::config::{Config, Home};
use crate::folder::{self, Ev, Spec};
use crate::{Error, Result};

/// Reconnect delays: start short, double, cap low enough that a device
/// coming back is found within the 5 s target (ARCHITECTURE targets).
const BACKOFF_MIN: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(2);
const DIAL_TIMEOUT: Duration = Duration::from_secs(3);

/// Folder senders by id, and which folders each peer shares.
struct Routes {
    folders: HashMap<FolderId, Sender<Ev>>,
    shared: HashMap<DeviceId, Vec<FolderId>>,
    link_no: AtomicU64,
}

impl Routes {
    fn route(&self, peer: &DeviceId, opening: &[u8]) -> Option<(FolderId, Sender<Ev>)> {
        let folder = FolderId::from_slice(opening)?;
        if !self.shared.get(peer)?.contains(&folder) {
            return None;
        }
        Some((folder, self.folders.get(&folder)?.clone()))
    }
}

/// Build a folder's spec from the config.
pub fn spec(home: &Home, cfg: &Config, me: DeviceId, i: usize) -> Result<Spec> {
    let f = &cfg.folders[i];
    let mut names = BTreeMap::new();
    names.insert(me, cfg.name.clone());
    for p in &cfg.peers {
        names.insert(p.device_id()?, p.name.clone());
    }
    Ok(Spec {
        device: me,
        folder: f.folder_id()?,
        name: f.name.clone(),
        path: f.path.clone(),
        index: home.index_path(&f.id),
        status: home.status_dir().join(format!("{}.json", f.id)),
        chunk_key: f.folder_key()?.chunk_key(),
        device_names: names,
    })
}

pub async fn run(home: Home, stop_on_stdin_close: bool) -> Result<()> {
    let _lock = home.lock()?;
    let cfg = home.load()?;
    let key = home.key()?;
    let me = key.id();
    let node = Node::bind(&key, cfg.listen).await?;
    println!(
        "syncmax {} ({}) listening on {:?}",
        me,
        cfg.name,
        node.local_addrs()
    );

    let mut threads = Vec::new();
    let mut folders = HashMap::new();
    let mut watchers = Vec::new();
    for i in 0..cfg.folders.len() {
        let spec = spec(&home, &cfg, me, i)?;
        let (tx, rx) = std::sync::mpsc::channel();
        watchers.push(watch(spec.path.clone(), tx.clone())?);
        folders.insert(spec.folder, tx);
        let name = spec.name.clone();
        threads.push((name, std::thread::spawn(move || folder::run(spec, rx))));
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
    let routes = Arc::new(Routes {
        folders,
        shared,
        link_no: AtomicU64::new(0),
    });

    tokio::spawn(accept_loop(node.clone(), routes.clone()));
    for p in cfg.peers.iter().filter(|p| p.dial) {
        let Some(addr) = p.addr else { continue };
        let peer = p.device_id()?;
        for f in &routes.shared[&peer] {
            if routes.folders.contains_key(f) {
                tokio::spawn(dial_loop(node.clone(), routes.clone(), peer, addr, *f));
            }
        }
    }

    wait_for_stop(stop_on_stdin_close).await;
    println!("syncmax: stopping");
    for tx in routes.folders.values() {
        let _ = tx.send(Ev::Stop);
    }
    let mut failed = None;
    for (name, t) in threads {
        match t.join() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => failed = Some(format!("folder {name}: {e}")),
            Err(_) => failed = Some(format!("folder {name}: thread panicked")),
        }
    }
    drop(watchers);
    node.close().await;
    match failed {
        Some(e) => Err(Error::Engine(e)),
        None => Ok(()),
    }
}

/// Stop on Ctrl-C, or, if asked, when stdin closes: a parent process (the
/// bench) can stop the daemon cleanly on Windows by closing its stdin, so
/// peers see the connection close at once instead of after an idle timeout.
async fn wait_for_stop(on_stdin_close: bool) {
    let stdin_closed = async {
        if !on_stdin_close {
            return std::future::pending().await;
        }
        let mut stdin = tokio::io::stdin();
        let mut buf = [0u8; 64];
        loop {
            match stdin.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = stdin_closed => {}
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
            eprintln!("syncmax: file watcher: {e}; scanning");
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
                eprintln!("syncmax: incoming connection failed: {e}");
                continue;
            }
        };
        if link.alpn != SYNC_ALPN {
            // Pairing runs only from `syncmax pair listen`, never here.
            link.closer().close("not accepted");
            continue;
        }
        let Some((_, tx)) = routes.route(&link.remote, &link.opening) else {
            eprintln!(
                "syncmax: refused {}: not a paired device for that folder",
                link.remote.short()
            );
            link.closer().close("unknown device or folder");
            continue;
        };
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
            eprintln!(
                "syncmax: cannot reach {} at {addr} ({why}); retrying",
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
            closer: closer.clone(),
        })
        .is_err()
    {
        return;
    }
    let write = tokio::spawn(async move {
        while let Some(f) = queued.recv().await {
            if let Err(e) = writer.send(&f).await {
                eprintln!("syncmax: send to {}: {e}", peer.short());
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
                eprintln!("syncmax: link to {} closed: {e}", peer.short());
                break;
            }
        }
    }
    let _ = tx.send(Ev::Down { peer, link_no });
    closer.close("done");
    write.abort();
}
