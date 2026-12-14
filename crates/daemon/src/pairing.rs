//! Pairing a new device (`syncmax pair listen` and `syncmax pair dial`).
//! Each binds its own node at the configured address, so the daemon must
//! not be running.

use std::path::PathBuf;
use std::sync::Arc;

use syncmax_crypto::pair::{Grant, PairSecret};
use syncmax_crypto::{DeviceRecord, FolderKey};
use syncmax_net::pair::{self, PairCode};
use syncmax_net::{Node, PAIR_ALPN};
use syncmax_types::DeviceId;

use crate::config::{FolderConf, Home, PeerConf, hex};
use crate::daemon;
use crate::folder::{self, now};
use crate::opener::Opener;
use crate::{Error, Result};

/// When both sides know each other's address, the smaller id dials.
fn should_dial(me: &DeviceId, peer: &DeviceId, have_addr: bool) -> bool {
    have_addr && me < peer
}

/// What pairing set up: the other device's name and the folder's name.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub peer_name: String,
    pub folder_name: String,
}

/// New device: show a code (through `show`), wait for one pairing attempt,
/// and set up the granted folder at `path`.
pub async fn listen(
    home: &Home,
    path: PathBuf,
    opener: Arc<dyn Opener>,
    show: impl FnOnce(&PairCode),
) -> Result<Outcome> {
    let mut cfg = home.load()?;
    let key = home.key()?;
    let me = key.id();
    let node = Node::bind(&key, cfg.listen).await?;
    let addr = *node
        .local_addrs()
        .first()
        .ok_or_else(|| Error::Config("node has no address".into()))?;
    if addr.ip().is_unspecified() {
        return Err(Error::Config(format!(
            "listen address {addr} is not one a peer can dial; set a concrete IP in config.json"
        )));
    }
    let secret = PairSecret::generate();
    let code = PairCode {
        device: me,
        addr,
        secret: secret.clone(),
    };
    show(&code);
    let result = loop {
        let Some(r) = node.accept().await else {
            return Err(Error::Config("node closed".into()));
        };
        let mut link = match r {
            Ok(l) if l.alpn == PAIR_ALPN => l,
            Ok(l) => {
                l.closer().close("pairing only");
                continue;
            }
            Err(e) => {
                eprintln!("syncmax: incoming connection failed: {e}");
                continue;
            }
        };
        break pair::listen(&mut link, me, &secret, &cfg.name).await;
    };
    node.close().await;
    // One attempt per code: a wrong code ends it, so it cannot be guessed.
    let paired = result?;
    let g = &paired.grant;
    let dialer_name = g
        .records
        .iter()
        .find(|r| r.record.device == paired.dialer)
        .map_or_else(|| paired.dialer.short(), |r| r.record.name.clone());
    let fc = FolderConf {
        id: g.folder.to_string(),
        key: hex(&g.folder_key.0),
        name: g.folder_name.clone(),
        path,
    };
    if cfg.folders.iter().any(|f| f.id == fc.id) {
        return Err(Error::Config(format!("folder {} is already here", fc.name)));
    }
    cfg.folders.push(fc);
    add_peer(
        &mut cfg.peers,
        PeerConf {
            id: paired.dialer.to_string(),
            name: dialer_name.clone(),
            addr: paired.dialer_addr,
            dial: should_dial(&me, &paired.dialer, paired.dialer_addr.is_some()),
            folders: vec![g.folder.to_string()],
        },
    );
    folder::create(&daemon::spec(
        home,
        &cfg,
        me,
        cfg.folders.len() - 1,
        opener,
    )?)?;
    home.save(&cfg)?;
    Ok(Outcome {
        peer_name: dialer_name,
        folder_name: g.folder_name.clone(),
    })
}

/// Existing device: dial the code's device and grant it `folder_name`.
pub async fn dial(home: &Home, code: &str, folder_name: Option<&str>) -> Result<Outcome> {
    let mut cfg = home.load()?;
    let key = home.key()?;
    let me = key.id();
    let code: PairCode = code.parse()?;
    let fc = match folder_name {
        Some(n) => cfg.folders.iter().find(|f| f.name == n),
        None if cfg.folders.len() == 1 => cfg.folders.first(),
        None => None,
    }
    .ok_or_else(|| Error::Config("name the folder to share with --folder".into()))?
    .clone();
    let node = Node::bind(&key, cfg.listen).await?;
    let my_addr = node
        .local_addrs()
        .first()
        .copied()
        .filter(|a| !a.ip().is_unspecified());
    let folder_key: FolderKey = fc.folder_key()?;
    let record = |device, name: &str| {
        DeviceRecord {
            device,
            name: name.to_string(),
            added_by: me,
            added_at: now(),
        }
        .sign(&key)
    };
    let my_name = cfg.name.clone();
    let name = pair::dial(&node, &code, my_addr, |name| Grant {
        folder: fc.folder_id().expect("checked when loaded"),
        folder_key: folder_key.clone(),
        folder_name: fc.name.clone(),
        records: vec![record(code.device, name), record(me, &my_name)],
    })
    .await;
    node.close().await;
    let name = name?;
    add_peer(
        &mut cfg.peers,
        PeerConf {
            id: code.device.to_string(),
            name: name.clone(),
            addr: Some(code.addr),
            // The new device cannot dial us if we sent no address.
            dial: my_addr.is_none() || should_dial(&me, &code.device, true),
            folders: vec![fc.id.clone()],
        },
    );
    home.save(&cfg)?;
    Ok(Outcome {
        peer_name: name,
        folder_name: fc.name,
    })
}

/// Add a peer, or add the folder to a peer already known.
fn add_peer(peers: &mut Vec<PeerConf>, p: PeerConf) {
    match peers.iter_mut().find(|q| q.id == p.id) {
        Some(q) => {
            for f in p.folders {
                if !q.folders.contains(&f) {
                    q.folders.push(f);
                }
            }
            q.addr = p.addr.or(q.addr);
            q.dial = p.dial;
            q.name = p.name;
        }
        None => peers.push(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_side_dials() {
        let (a, b) = (DeviceId([1; 32]), DeviceId([2; 32]));
        assert!(should_dial(&a, &b, true));
        assert!(!should_dial(&b, &a, true));
        assert!(!should_dial(&a, &b, false));
    }
}
