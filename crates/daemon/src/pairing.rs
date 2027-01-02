//! Pairing two devices and recording the result in the home's config.
//!
//! The device that shows a code listens; the other dials. The code says
//! whether the listener gives one of its folders or takes one
//! (`syncmax_net::pair`). [`answer`] runs the listener's side on a link, from
//! the daemon's pairing inbox (the app) or from [`listen`]'s own node (the
//! CLI, with the daemon stopped). [`dial`] runs the other side.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use syncmax_crypto::pair::{Grant, PairSecret};
use syncmax_crypto::{DeviceKey, DeviceRecord};
use syncmax_net::pair::{self, Mode, PairCode, Paired};
use syncmax_net::{Link, Node, PAIR_ALPN};
use syncmax_types::DeviceId;

use crate::config::{Config, FolderConf, Home, PeerConf, hex};
use crate::daemon;
use crate::folder::{self, now};
use crate::opener::Opener;
use crate::places;
use crate::{Error, Result};

/// What this device brings to a pairing.
#[derive(Debug, Clone)]
pub enum Offer {
    /// Share this folder (by name; None if the device has only one).
    Give(Option<String>),
    /// Receive a folder and keep it here (a path, or a location the opener
    /// understands).
    Take(PathBuf),
    /// Receive a folder into a new folder under this parent, named after
    /// the folder (`places::received_dir`, D26). A desktop path only.
    TakeInto(PathBuf),
}

impl Offer {
    /// Where a received folder goes. Under a `TakeInto` parent this makes
    /// the folder, so call it only once the folder is known to be new.
    fn place(&self, folder_name: &str) -> Result<PathBuf> {
        match self {
            Offer::Take(path) => Ok(path.clone()),
            Offer::TakeInto(parent) => places::received_dir(parent, folder_name),
            Offer::Give(_) => Err(Error::Config("this side gives a folder".into())),
        }
    }

    /// Refuse a place that syncs another folder already. Checked before a
    /// code is shown or used: later, the other device has recorded this one.
    pub fn check(&self, cfg: &Config) -> Result<()> {
        match self {
            Offer::Take(path) => cfg.check_free(path),
            // `TakeInto` only takes a new or empty folder.
            Offer::Give(_) | Offer::TakeInto(_) => Ok(()),
        }
    }

    fn mode(&self) -> Mode {
        match self {
            Offer::Give(_) => Mode::Gives,
            Offer::Take(_) | Offer::TakeInto(_) => Mode::Takes,
        }
    }
}

/// What pairing set up: the other device's name and the folder's name.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub peer_name: String,
    pub folder_name: String,
}

/// When both sides know each other's address, the smaller id dials.
fn should_dial(me: &DeviceId, peer: &DeviceId, have_addr: bool) -> bool {
    have_addr && me < peer
}

/// A fresh code for this device at `addr`. Show it once; it works once.
pub fn new_code(me: DeviceId, addr: SocketAddr, offer: &Offer) -> PairCode {
    PairCode {
        device: me,
        addr,
        secret: PairSecret::generate(),
        mode: offer.mode(),
    }
}

fn find_folder<'a>(cfg: &'a Config, name: Option<&str>) -> Result<&'a FolderConf> {
    match name {
        Some(n) => cfg.folders.iter().find(|f| f.name == n),
        None if cfg.folders.len() == 1 => cfg.folders.first(),
        None => None,
    }
    .ok_or_else(|| Error::Config("name the folder to share".into()))
}

/// When a device let in now counts as let in: after any removal known here.
fn let_in_at(fc: &FolderConf, device: &DeviceId) -> i64 {
    let gone = fc.removed.get(&device.to_string());
    now().max(gone.map_or(0, |g| g.at.saturating_add(1)))
}

/// A grant of `fc` to `peer`, signed by this device.
fn make_grant(
    key: &DeviceKey,
    my_name: &str,
    fc: &FolderConf,
    peer: DeviceId,
    peer_name: &str,
) -> Grant {
    let record = |device, name: &str| {
        DeviceRecord {
            device,
            name: name.to_string(),
            added_by: key.id(),
            added_at: let_in_at(fc, &device),
        }
        .sign(key)
    };
    Grant {
        folder: fc.folder_id().expect("checked when loaded"),
        folder_key: fc.folder_key().expect("checked when loaded"),
        folder_name: fc.name.clone(),
        records: vec![record(peer, peer_name), record(key.id(), my_name)],
    }
}

/// Save what pairing agreed: the peer, and the folder if this side took it.
fn record(
    home: &Home,
    offer: &Offer,
    p: Paired,
    dial: bool,
    opener: Arc<dyn Opener>,
) -> Result<Outcome> {
    let _writing = home.writing();
    let mut cfg = home.load()?;
    let me = home.key()?.id();
    // Zero for the device that gave the folder: only the others know when
    // it was let in, and their lists tell.
    let mut since = 0;
    let fc = match (offer, p.grant) {
        (Offer::Give(name), None) => {
            let fc = find_folder(&cfg, name.as_deref())?.clone();
            since = let_in_at(&fc, &p.peer);
            for f in cfg.folders.iter_mut().filter(|f| f.id == fc.id) {
                f.removed.remove(&p.peer.to_string());
            }
            fc
        }
        (Offer::Take(_) | Offer::TakeInto(_), Some(g)) => {
            let id = g.folder.to_string();
            if cfg.folders.iter().any(|f| f.id == id) {
                return Err(Error::Config(format!(
                    "folder {} is already here",
                    g.folder_name
                )));
            }
            let fc = FolderConf {
                id,
                key: hex(&g.folder_key.0),
                name: g.folder_name.clone(),
                path: offer.place(&g.folder_name)?,
                paused: false,
                rules: None,
                since: g
                    .records
                    .iter()
                    .find(|r| r.record.device == me)
                    .map_or(0, |r| r.record.added_at),
                removed: Default::default(),
                left: None,
            };
            if let Some(dest) = home.set_aside(&fc.id, now())? {
                syncmax_types::log!(
                    "a folder was here before; its old index was set aside",
                    "{} in {}",
                    fc.name,
                    dest.display()
                );
            }
            cfg.folders.push(fc.clone());
            let i = cfg.folders.len() - 1;
            folder::create(&daemon::spec(home, &cfg, me, i, opener)?)?;
            fc
        }
        _ => unreachable!("the protocol checks the mode on both sides"),
    };
    add_peer(
        &mut cfg.peers,
        PeerConf {
            id: p.peer.to_string(),
            name: p.peer_name.clone(),
            addr: p.peer_addr,
            dial,
            paired: [(fc.id.clone(), now())].into(),
            folders: vec![fc.id.clone()],
            joined: Default::default(),
            since: [(fc.id.clone(), since)].into(),
        },
    );
    home.save(&cfg)?;
    Ok(Outcome {
        peer_name: p.peer_name,
        folder_name: fc.name,
    })
}

/// The listener's side on a pairing link: confirm `secret`, give or take
/// a folder as `offer` says, and save the result. One attempt per code: a
/// wrong code ends it, so it cannot be guessed.
pub async fn answer(
    home: &Home,
    link: &mut Link,
    secret: &PairSecret,
    offer: &Offer,
    opener: Arc<dyn Opener>,
) -> Result<Outcome> {
    let cfg = home.load()?;
    offer.check(&cfg)?;
    let key = home.key()?;
    let me = key.id();
    let give: Option<pair::MakeGrant> = match offer {
        Offer::Give(name) => {
            let fc = find_folder(&cfg, name.as_deref())?.clone();
            let (my_name, peer) = (cfg.name.clone(), link.remote);
            Some(Box::new(move |peer_name: &str| {
                make_grant(&key, &my_name, &fc, peer, peer_name)
            }))
        }
        Offer::Take(_) | Offer::TakeInto(_) => None,
    };
    let p = pair::listen(link, me, secret, &cfg.name, give).await?;
    let dial = should_dial(&me, &p.peer, p.peer_addr.is_some());
    record(home, offer, p, dial, opener)
}

/// The listener's side with its own node at the configured address (the
/// CLI; the daemon must be stopped): show a code through `show`, then
/// answer the first pairing link.
pub async fn listen(
    home: &Home,
    offer: Offer,
    opener: Arc<dyn Opener>,
    show: impl FnOnce(&PairCode),
) -> Result<Outcome> {
    let cfg = home.load()?;
    offer.check(&cfg)?;
    let key = home.key()?;
    if let Offer::Give(name) = &offer {
        find_folder(&cfg, name.as_deref())?;
    }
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
    let code = new_code(key.id(), addr, &offer);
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
                syncmax_types::log!("an incoming connection failed", "{e}");
                continue;
            }
        };
        break answer(home, &mut link, &code.secret, &offer, opener).await;
    };
    node.close().await;
    result
}

/// The dialer's side: pair with the device that shows `code`, using
/// `node`. `my_addr` is where this device can be dialed; None means the
/// other device never dials it (a phone), so this device always dials.
pub async fn dial(
    home: &Home,
    node: &Node,
    my_addr: Option<SocketAddr>,
    code: &PairCode,
    offer: &Offer,
    opener: Arc<dyn Opener>,
) -> Result<Outcome> {
    let wanted = match code.mode {
        Mode::Gives => Mode::Takes,
        Mode::Takes => Mode::Gives,
    };
    if offer.mode() != wanted {
        return Err(Error::Config(match code.mode {
            Mode::Gives => "that code shares a folder: choose where to keep it".into(),
            Mode::Takes => "that code asks for a folder: choose one to share".into(),
        }));
    }
    let cfg = home.load()?;
    offer.check(&cfg)?;
    let key = home.key()?;
    let fc = match offer {
        Offer::Give(name) => Some(find_folder(&cfg, name.as_deref())?.clone()),
        Offer::Take(_) | Offer::TakeInto(_) => None,
    };
    let make = |peer_name: &str| {
        let fc = fc.as_ref().expect("asked only when this side gives");
        make_grant(&key, &cfg.name, fc, code.device, peer_name)
    };
    let p = pair::dial(node, code, &cfg.name, my_addr, make).await?;
    let dial = my_addr.is_none() || should_dial(&key.id(), &code.device, true);
    record(home, offer, p, dial, opener)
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
            q.paired.extend(p.paired);
            q.since.extend(p.since);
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
