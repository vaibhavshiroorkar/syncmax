//! Who is in a folder (D61): devices that sync a folder tell each other
//! which other devices they share it with, so everyone syncs directly and
//! the device that showed the pairing codes can be off.
//!
//! A list goes only to a device already paired for that folder, and is
//! believed only from one; the link proves which device speaks. Nobody
//! gains a right by this: whoever has a folder can already pair others
//! with it. A listed device syncs like a paired one, as direct links check
//! the device and not the folder key. Folder keys never travel here.
//!
//! Lists have a protocol of their own, `syncmax/members/1`. A version
//! without it refuses the connection and syncs on.

use std::net::{IpAddr, SocketAddr};

use serde::{Deserialize, Serialize};
use syncmax_types::DeviceId;

use crate::config::{Config, Home, PeerConf};
use crate::folder::now;
use crate::{MAX_DEVICE_NAME, Result};

/// The most devices a folder takes from lists, so a broken or hostile
/// device cannot fill the config.
pub const MAX_MEMBERS: usize = 64;
/// The largest list read; [`MAX_MEMBERS`] of the longest names fit.
pub const MAX_LIST: usize = 128 << 10;

/// One device on a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub id: String,
    pub name: String,
    /// Where it can be dialed; None for a phone.
    pub addr: Option<SocketAddr>,
}

/// A device this one now shares the folder with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Joined {
    pub device: DeviceId,
    pub name: String,
    /// Where to dial it, if this side dials.
    pub dial: Option<SocketAddr>,
}

/// What a list taught this device.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Learned {
    pub joined: Vec<Joined>,
    /// Names of devices it cannot reach: two phones do not listen.
    pub names: Vec<(DeviceId, String)>,
}

/// The devices `cfg` shares `folder` with, as sent to another one.
pub fn list(cfg: &Config, folder: &str) -> Vec<u8> {
    let members: Vec<Member> = cfg
        .peers
        .iter()
        .filter(|p| p.folders.iter().any(|f| f == folder))
        .take(MAX_MEMBERS)
        .map(|p| Member {
            id: p.id.clone(),
            name: p.name.clone(),
            addr: p.addr,
        })
        .collect();
    serde_json::to_vec(&members).expect("a list serializes")
}

/// Take in the list `from` sent for `folder`, and save what is new.
pub fn learn(
    home: &Home,
    me: DeviceId,
    folder: &str,
    from: DeviceId,
    list: &[u8],
) -> Result<Learned> {
    let members: Vec<Member> = serde_json::from_slice(list)
        .map_err(|e| crate::Error::Config(format!("a device sent a bad list: {e}")))?;
    let _writing = home.writing();
    let mut cfg = home.load()?;
    let learned = merge(&mut cfg, me, folder, from, members);
    if learned != Learned::default() {
        home.save(&cfg)?;
    }
    Ok(learned)
}

fn shares(p: &PeerConf, folder: &str) -> bool {
    p.folders.iter().any(|f| f == folder)
}

fn merge(
    cfg: &mut Config,
    me: DeviceId,
    folder: &str,
    from: DeviceId,
    members: Vec<Member>,
) -> Learned {
    let mut out = Learned::default();
    let from = from.to_string();
    // Either may have gone since the connection was let in.
    let here = cfg.folders.iter().any(|f| f.id == folder);
    if !here || !cfg.peers.iter().any(|p| p.id == from && shares(p, folder)) {
        return out;
    }
    let listens = cfg.listen.port() != 0;
    let mut room =
        MAX_MEMBERS.saturating_sub(cfg.peers.iter().filter(|p| shares(p, folder)).count());
    for m in members.into_iter().take(MAX_MEMBERS) {
        let Ok(device) = m.id.parse::<DeviceId>() else {
            continue;
        };
        // One spelling in the config, whatever was sent.
        let id = device.to_string();
        let known = cfg.peers.iter().position(|p| p.id == id);
        if device == me || known.is_some_and(|i| shares(&cfg.peers[i], folder)) {
            continue;
        }
        let name = clean(&m.name, device);
        let addr = m.addr.filter(can_dial);
        if known.is_none() && addr.is_none() && !listens {
            let full = cfg.names.len() >= MAX_MEMBERS && !cfg.names.contains_key(&id);
            if !full && cfg.names.get(&id) != Some(&name) {
                cfg.names.insert(id, name.clone());
                out.names.push((device, name));
            }
            continue;
        }
        if room == 0 {
            break;
        }
        room -= 1;
        // A device known from another folder keeps what pairing told.
        let i = known.unwrap_or_else(|| {
            cfg.peers.push(PeerConf {
                id,
                name,
                addr,
                dial: addr.is_some() && (!listens || me < device),
                ..Default::default()
            });
            cfg.peers.len() - 1
        });
        let p = &mut cfg.peers[i];
        p.folders.push(folder.to_string());
        p.joined.insert(folder.to_string(), now());
        out.joined.push(Joined {
            device,
            name: p.name.clone(),
            dial: p.addr.filter(|_| p.dial),
        });
    }
    out
}

/// A name from elsewhere, held to what this device allows for its own.
fn clean(name: &str, device: DeviceId) -> String {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_DEVICE_NAME)
        .collect();
    match name.trim() {
        "" => device.short(),
        n => n.into(),
    }
}

fn can_dial(a: &SocketAddr) -> bool {
    let broadcast = matches!(a.ip(), IpAddr::V4(ip) if ip.is_broadcast());
    a.port() != 0 && !a.ip().is_unspecified() && !a.ip().is_multicast() && !broadcast
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::FolderConf;

    const ME: DeviceId = DeviceId([5; 32]);
    const HOST: DeviceId = DeviceId([6; 32]);
    const DOCS: &str = "docs-id";

    fn peer(device: DeviceId, folders: &[&str]) -> PeerConf {
        PeerConf {
            id: device.to_string(),
            name: "host".into(),
            folders: folders.iter().map(|f| f.to_string()).collect(),
            ..Default::default()
        }
    }

    /// This device, sharing "docs" with HOST; "other" is here too, alone.
    fn config(listen: &str) -> Config {
        let folder = |id: &str| FolderConf {
            id: id.into(),
            key: String::new(),
            name: id.into(),
            path: id.into(),
            paused: false,
            rules: None,
        };
        Config {
            name: "me".into(),
            listen: listen.parse().unwrap(),
            folders: vec![folder(DOCS), folder("other")],
            peers: vec![peer(HOST, &[DOCS])],
            clouds: Vec::new(),
            names: Default::default(),
        }
    }

    fn member(n: u8, addr: Option<&str>) -> Member {
        Member {
            id: DeviceId([n; 32]).to_string(),
            name: format!("device {n}"),
            addr: addr.map(|a| a.parse().unwrap()),
        }
    }

    const PC: &str = "192.168.1.9:45170";

    fn take(cfg: &mut Config, members: Vec<Member>) -> Learned {
        merge(cfg, ME, DOCS, HOST, members)
    }

    #[test]
    fn exactly_one_of_two_pcs_dials_and_a_phone_always_does() {
        let mut pc = config("0.0.0.0:45170");
        let l = take(&mut pc, vec![member(1, Some(PC)), member(9, Some(PC))]);
        let dials: Vec<_> = l.joined.iter().map(|j| j.dial.is_some()).collect();
        assert_eq!(dials, [false, true], "the smaller id dials");
        let mut phone = config("0.0.0.0:0");
        let l = take(&mut phone, vec![member(1, Some(PC)), member(9, Some(PC))]);
        assert!(l.joined.iter().all(|j| j.dial.is_some()));
        // The same list again is no news.
        let again = take(&mut phone, vec![member(1, Some(PC))]);
        assert_eq!(again, Learned::default());
    }

    #[test]
    fn a_phone_keeps_only_the_name_of_another_phone() {
        let mut phone = config("0.0.0.0:0");
        let l = take(&mut phone, vec![member(9, None)]);
        assert!(l.joined.is_empty() && phone.peers.len() == 1);
        assert_eq!(l.names, [(DeviceId([9; 32]), "device 9".into())]);
        // A PC waits for it to dial.
        let mut pc = config("0.0.0.0:45170");
        let l = take(&mut pc, vec![member(9, None)]);
        assert_eq!(l.joined[0].dial, None);
        assert_eq!(pc.peers.len(), 2);
    }

    #[test]
    fn only_a_device_of_that_folder_is_believed() {
        let news = || vec![member(9, Some(PC))];
        let mut cfg = config("0.0.0.0:45170");
        let stranger = DeviceId([7; 32]);
        for (folder, from) in [(DOCS, stranger), ("other", HOST), ("not here", HOST)] {
            assert_eq!(
                merge(&mut cfg, ME, folder, from, news()),
                Learned::default()
            );
        }
        assert_eq!(cfg.peers.len(), 1);
        // And it lets the newcomer into that folder only.
        take(&mut cfg, news());
        assert_eq!(cfg.peers[1].folders, [DOCS]);
    }

    #[test]
    fn a_list_cannot_change_a_known_device() {
        let mut cfg = config("0.0.0.0:45170");
        let friend = DeviceId([9; 32]);
        let mut p = peer(friend, &["other"]);
        p.name = "Friend".into();
        p.addr = Some("192.168.1.2:45170".parse().unwrap());
        cfg.peers.push(p);
        let mut host = member(6, Some(PC));
        host.name = "renamed".into();
        take(
            &mut cfg,
            vec![member(9, Some(PC)), host, member(5, Some(PC))],
        );
        assert_eq!(cfg.peers.len(), 2, "this device itself is not added");
        assert_eq!(
            (cfg.peers[0].name.as_str(), cfg.peers[0].addr),
            ("host", None)
        );
        assert_eq!(cfg.peers[1].name, "Friend");
        assert_eq!(cfg.peers[1].addr.unwrap().to_string(), "192.168.1.2:45170");
        assert_eq!(cfg.peers[1].folders, ["other", DOCS]);
    }

    #[test]
    fn bad_entries_are_cleaned_or_left_out() {
        let mut cfg = config("0.0.0.0:45170");
        let mut bad_id = member(1, Some(PC));
        bad_id.id = "../x".into();
        let mut odd = member(2, Some("0.0.0.0:1"));
        odd.name = format!("a\nb{}", "x".repeat(500));
        let mut empty = member(3, Some("224.0.0.1:5"));
        empty.name = "\t ".into();
        let l = take(&mut cfg, vec![bad_id, odd, empty]);
        assert_eq!(l.joined.len(), 2);
        assert!(l.joined[0].name.starts_with("abx"));
        assert_eq!(l.joined[0].name.chars().count(), MAX_DEVICE_NAME);
        assert_eq!(l.joined[1].name, DeviceId([3; 32]).short());
        assert!(cfg.peers[1..].iter().all(|p| p.addr.is_none() && !p.dial));
    }

    #[test]
    fn a_folder_takes_no_more_than_the_limit() {
        let mut cfg = config("0.0.0.0:45170");
        for start in [10u8, 90, 170] {
            take(
                &mut cfg,
                (start..start + 70).map(|n| member(n, None)).collect(),
            );
        }
        assert_eq!(cfg.peers.len(), MAX_MEMBERS);
        let longest = "\u{1F600}".repeat(MAX_DEVICE_NAME);
        cfg.peers.iter_mut().for_each(|p| p.name = longest.clone());
        assert!(list(&cfg, DOCS).len() < MAX_LIST);
    }
}
