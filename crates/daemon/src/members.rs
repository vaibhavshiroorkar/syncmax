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
//! Anyone in a folder can take a device out (D62). That travels with the
//! lists too. Every device then refuses the one taken out, which stops
//! sharing when it hears of it. Of a removal and a time of joining, the
//! later counts, so an old list brings nobody back and pairing again does.
//!
//! Lists have a protocol of their own, `syncmax/members/2`. A version
//! without it refuses the connection and syncs on, also with a device
//! that was taken out.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use syncmax_types::DeviceId;

use crate::config::{Config, Gone, Home, PeerConf};
use crate::folder::now;
use crate::{Error, MAX_DEVICE_NAME, Result};

/// The most devices a folder takes from lists, so a broken or hostile
/// device cannot fill the config.
pub const MAX_MEMBERS: usize = 64;
/// The most removals a folder keeps; the oldest go first.
const MAX_GONE: usize = 64;
/// The largest list read; the most devices with the longest names fit.
pub const MAX_LIST: usize = 128 << 10;
/// A time further ahead than this is a wrong clock, or a try to win
/// against every later change.
const AHEAD: i64 = Duration::from_secs(24 * 60 * 60).as_nanos() as i64;

/// One device on a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub id: String,
    pub name: String,
    /// Where it can be dialed; None for a phone.
    pub addr: Option<SocketAddr>,
    /// When it was let in.
    #[serde(default)]
    pub since: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct Removal {
    id: String,
    #[serde(flatten)]
    gone: Gone,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct List {
    members: Vec<Member>,
    removed: Vec<Removal>,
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
    /// Devices it must no longer sync the folder with: one taken out, or
    /// all of them if this device was.
    pub cut: Vec<DeviceId>,
    /// Those taken out that can be dialed, to tell them.
    pub tell: Vec<(DeviceId, SocketAddr)>,
    /// The config changed.
    changed: bool,
}

/// What to tell `to` about `folder`: who is in it and who was taken out.
/// A device taken out itself hears only that.
pub fn list(cfg: &Config, folder: &str, to: DeviceId) -> Vec<u8> {
    let mut list = List::default();
    let removed = cfg.folders.iter().filter(|f| f.id == folder);
    list.removed = removed
        .flat_map(|f| &f.removed)
        .map(|(id, gone)| Removal {
            id: id.clone(),
            gone: gone.clone(),
        })
        .collect();
    let to = to.to_string();
    if list.removed.iter().any(|r| r.id == to) {
        list.removed.retain(|r| r.id == to);
    } else {
        let peers = cfg.peers.iter().filter(|p| shares(p, folder));
        list.members = peers
            .take(MAX_MEMBERS)
            .map(|p| Member {
                id: p.id.clone(),
                name: p.name.clone(),
                addr: p.addr,
                since: since(p, folder),
            })
            .collect();
    }
    serde_json::to_vec(&list).expect("a list serializes")
}

/// `device` was taken out of `folder`, as far as this device knows.
pub fn is_removed(home: &Home, folder: &str, device: DeviceId) -> Result<bool> {
    let cfg = home.load()?;
    let id = device.to_string();
    Ok(cfg
        .folders
        .iter()
        .any(|f| f.id == folder && f.removed.contains_key(&id)))
}

/// Take a device out of a folder. The daemon must be stopped; once it
/// runs, the others hear of it.
pub fn remove(home: &Home, folder: &str, device: &str) -> Result<()> {
    let me = home.key()?.id();
    let _writing = home.writing();
    let mut cfg = home.load()?;
    if cfg
        .clouds
        .iter()
        .any(|c| c.folders.iter().any(|f| f == folder))
    {
        return Err(Error::Config(
            "This folder also syncs through cloud storage, which the device could still read. Start a new share instead.".into(),
        ));
    }
    let Some(p) = cfg
        .peers
        .iter()
        .find(|p| p.id == device && shares(p, folder))
    else {
        return Err(Error::Config("That device is not in this folder.".into()));
    };
    let gone = Gone {
        name: p.name.clone(),
        by: me.to_string(),
        by_name: cfg.name.clone(),
        // Also later than its joining if this clock is behind.
        at: now().max(since(p, folder).saturating_add(1)),
        addr: p.addr,
    };
    take_out(&mut cfg, folder, device, gone);
    home.save(&cfg)
}

/// Take in the list `from` sent for `folder`, and save what is new.
pub fn learn(
    home: &Home,
    me: DeviceId,
    folder: &str,
    from: DeviceId,
    list: &[u8],
) -> Result<Learned> {
    let list: List = serde_json::from_slice(list)
        .map_err(|e| Error::Config(format!("a device sent a bad list: {e}")))?;
    let _writing = home.writing();
    let mut cfg = home.load()?;
    let learned = merge(&mut cfg, me, folder, from, list);
    if learned.changed {
        home.save(&cfg)?;
    }
    Ok(learned)
}

fn shares(p: &PeerConf, folder: &str) -> bool {
    p.folders.iter().any(|f| f == folder)
}

fn since(p: &PeerConf, folder: &str) -> i64 {
    p.since.get(folder).copied().unwrap_or(0)
}

/// Forget that `folder` is shared with the devices `which` picks.
fn unshare(cfg: &mut Config, folder: &str, which: impl Fn(&PeerConf) -> bool) {
    cfg.peers.retain_mut(|p| {
        if !shares(p, folder) || !which(p) {
            return true;
        }
        p.folders.retain(|f| f != folder);
        for times in [&mut p.paired, &mut p.joined, &mut p.since] {
            times.remove(folder);
        }
        !p.folders.is_empty()
    });
}

fn take_out(cfg: &mut Config, folder: &str, device: &str, gone: Gone) {
    unshare(cfg, folder, |p| p.id == device);
    for f in cfg.folders.iter_mut().filter(|f| f.id == folder) {
        f.removed.insert(device.to_string(), gone.clone());
        while f.removed.len() > MAX_GONE {
            let oldest = f.removed.iter().min_by_key(|(_, g)| g.at);
            let id = oldest.expect("not empty").0.clone();
            f.removed.remove(&id);
        }
    }
}

fn merge(cfg: &mut Config, me: DeviceId, folder: &str, from: DeviceId, list: List) -> Learned {
    let mut out = Learned::default();
    // Either may have gone since the connection was let in.
    let here = cfg.folders.iter().any(|f| f.id == folder);
    let sender = from.to_string();
    if !here
        || !cfg
            .peers
            .iter()
            .any(|p| p.id == sender && shares(p, folder))
    {
        return out;
    }
    removals(cfg, me, folder, from, list.removed, &mut out);
    // If this device is out, nobody is left to learn of.
    if !cfg
        .folders
        .iter()
        .any(|f| f.id == folder && f.left.is_some())
    {
        additions(cfg, me, folder, list.members, &mut out);
    }
    out
}

fn removals(
    cfg: &mut Config,
    me: DeviceId,
    folder: &str,
    from: DeviceId,
    removed: Vec<Removal>,
    out: &mut Learned,
) {
    let latest = now().saturating_add(AHEAD);
    for r in removed.into_iter().take(MAX_GONE) {
        let Ok(device) = r.id.parse::<DeviceId>() else {
            continue;
        };
        if device == from || r.gone.at > latest {
            continue;
        }
        let by = r.gone.by.parse::<DeviceId>().unwrap_or(from);
        let gone = Gone {
            name: clean(&r.gone.name, device),
            by: by.to_string(),
            by_name: clean(&r.gone.by_name, by),
            at: r.gone.at,
            addr: r.gone.addr.filter(can_dial),
        };
        let f = cfg
            .folders
            .iter_mut()
            .find(|f| f.id == folder)
            .expect("checked");
        if device == me {
            if gone.at < f.since {
                continue; // Let in again after that.
            }
            f.left = Some(gone);
            let sharing = cfg.peers.iter().filter(|p| shares(p, folder));
            out.cut = sharing.filter_map(|p| p.device_id().ok()).collect();
            unshare(cfg, folder, |_| true);
            out.changed = true;
            return;
        }
        let id = device.to_string();
        if f.removed.get(&id).is_some_and(|g| g.at >= gone.at) {
            continue;
        }
        let peer = cfg.peers.iter().find(|p| p.id == id && shares(p, folder));
        if let Some(p) = peer {
            if since(p, folder) > gone.at {
                continue;
            }
            out.cut.push(device);
            out.tell.extend(p.addr.map(|a| (device, a)));
        }
        take_out(cfg, folder, &id, gone);
        out.changed = true;
    }
}

fn additions(
    cfg: &mut Config,
    me: DeviceId,
    folder: &str,
    members: Vec<Member>,
    out: &mut Learned,
) {
    let listens = cfg.listen.port() != 0;
    let mut room =
        MAX_MEMBERS.saturating_sub(cfg.peers.iter().filter(|p| shares(p, folder)).count());
    for m in members.into_iter().take(MAX_MEMBERS) {
        let Ok(device) = m.id.parse::<DeviceId>() else {
            continue;
        };
        if device == me {
            continue;
        }
        // One spelling in the config, whatever was sent.
        let id = device.to_string();
        let let_in = match m.since > now().saturating_add(AHEAD) {
            true => now(),
            false => m.since,
        };
        let known = cfg.peers.iter().position(|p| p.id == id);
        if let Some(i) = known.filter(|i| shares(&cfg.peers[*i], folder)) {
            if let_in > since(&cfg.peers[i], folder) {
                cfg.peers[i].since.insert(folder.to_string(), let_in);
                out.changed = true;
            }
            continue;
        }
        let f = cfg
            .folders
            .iter_mut()
            .find(|f| f.id == folder)
            .expect("checked");
        if f.removed.get(&id).is_some_and(|g| g.at >= let_in) {
            continue;
        }
        let name = clean(&m.name, device);
        let addr = m.addr.filter(can_dial);
        if known.is_none() && addr.is_none() && !listens {
            // Let in again: pass that on, not the old removal.
            out.changed |= f.removed.remove(&id).is_some();
            let full = cfg.names.len() >= MAX_MEMBERS && !cfg.names.contains_key(&id);
            if !full && cfg.names.get(&id) != Some(&name) {
                cfg.names.insert(id, name.clone());
                out.names.push((device, name));
                out.changed = true;
            }
            continue;
        }
        if room == 0 {
            break;
        }
        room -= 1;
        f.removed.remove(&id);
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
        p.since.insert(folder.to_string(), let_in);
        out.changed = true;
        out.joined.push(Joined {
            device,
            name: p.name.clone(),
            dial: p.addr.filter(|_| p.dial),
        });
    }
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
            since: 0,
            removed: Default::default(),
            left: None,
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
            since: 0,
        }
    }

    const PC: &str = "192.168.1.9:45170";

    fn people(members: Vec<Member>) -> List {
        List {
            members,
            removed: Vec::new(),
        }
    }

    fn take(cfg: &mut Config, members: Vec<Member>) -> Learned {
        merge(cfg, ME, DOCS, HOST, people(members))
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
                merge(&mut cfg, ME, folder, from, people(news())),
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
        for n in 0..=255 {
            let gone = Gone {
                name: longest.clone(),
                by_name: longest.clone(),
                ..gone(i64::from(n))
            };
            take_out(&mut cfg, DOCS, &DeviceId([n; 32]).to_string(), gone);
        }
        assert_eq!(cfg.folders[0].removed.len(), MAX_GONE);
        let oldest = cfg.folders[0].removed.values().map(|g| g.at).min();
        assert_eq!(oldest, Some(192), "the newest stay");
        cfg.peers = (0..64).map(|n| peer(DeviceId([n; 32]), &[DOCS])).collect();
        cfg.peers.iter_mut().for_each(|p| p.name = longest.clone());
        assert!(list(&cfg, DOCS, HOST).len() < MAX_LIST);
    }

    fn gone(at: i64) -> Gone {
        Gone {
            name: "gone".into(),
            by: HOST.to_string(),
            by_name: "host".into(),
            at,
            addr: None,
        }
    }

    fn out(n: u8, at: i64) -> List {
        List {
            members: Vec::new(),
            removed: vec![Removal {
                id: DeviceId([n; 32]).to_string(),
                gone: gone(at),
            }],
        }
    }

    fn let_in(n: u8, since: i64) -> List {
        let m = member(n, Some(PC));
        people(vec![Member { since, ..m }])
    }

    /// Whatever order two devices hear it in, the later of the two counts.
    #[test]
    fn the_later_of_joining_and_removal_counts_in_any_order() {
        let has = |cfg: &Config| cfg.peers.iter().any(|p| p.id.starts_with("0909"));
        for (joined, removed, stays) in [(5, 9, false), (9, 5, true), (5, 5, false)] {
            for first in [true, false] {
                let mut cfg = config("0.0.0.0:45170");
                merge(&mut cfg, ME, DOCS, HOST, let_in(9, 1));
                let (a, b) = (let_in(9, joined), out(9, removed));
                let (a, b) = if first { (a, b) } else { (b, a) };
                merge(&mut cfg, ME, DOCS, HOST, a);
                merge(&mut cfg, ME, DOCS, HOST, b);
                assert_eq!(has(&cfg), stays, "{joined} {removed} {first}");
                let again = merge(&mut cfg, ME, DOCS, HOST, let_in(9, 1));
                assert_eq!(again, Learned::default());
                assert_eq!(has(&cfg), stays);
            }
        }
    }

    #[test]
    fn a_device_taken_out_leaves_and_does_not_spread_it() {
        let mut cfg = config("0.0.0.0:45170");
        cfg.folders[0].since = 7;
        merge(&mut cfg, ME, DOCS, HOST, let_in(9, 1));
        cfg.peers[1].folders.push("other".into());
        let old = merge(&mut cfg, ME, DOCS, HOST, out(5, 6));
        assert_eq!(old, Learned::default(), "it was let in after that");
        let l = merge(&mut cfg, ME, DOCS, HOST, out(5, 7));
        assert_eq!(l.cut, [HOST, DeviceId([9; 32])]);
        assert_eq!(cfg.peers.len(), 1, "the one of another folder stays");
        assert_eq!(cfg.peers[0].folders, ["other"]);
        assert!(cfg.folders[0].left.is_some() && cfg.folders[0].removed.is_empty());
    }

    #[test]
    fn a_device_taken_out_hears_only_that() {
        let mut cfg = config("0.0.0.0:45170");
        merge(&mut cfg, ME, DOCS, HOST, let_in(9, 1));
        merge(&mut cfg, ME, DOCS, HOST, out(8, 1));
        merge(&mut cfg, ME, DOCS, HOST, out(9, 2));
        let read = |to| serde_json::from_slice::<List>(&list(&cfg, DOCS, to)).unwrap();
        let (told, others) = (read(DeviceId([9; 32])), read(HOST));
        assert!(told.members.is_empty() && told.removed.len() == 1);
        assert!(others.members.len() == 1 && others.removed.len() == 2);
    }

    #[test]
    fn a_stranger_a_wrong_clock_and_the_sender_itself_remove_nobody() {
        let mut cfg = config("0.0.0.0:45170");
        merge(&mut cfg, ME, DOCS, HOST, let_in(9, 1));
        let friend = DeviceId([9; 32]);
        let far = now() + 2 * AHEAD;
        for (from, list) in [
            (DeviceId([7; 32]), out(9, 5)),
            (HOST, out(9, far)),
            (HOST, out(6, 5)),
            (friend, out(5, far)),
        ] {
            assert_eq!(merge(&mut cfg, ME, DOCS, from, list), Learned::default());
        }
        assert_eq!(cfg.peers.len(), 2);
        // Nor does a joining from the far future win over every removal.
        merge(&mut cfg, ME, DOCS, HOST, let_in(9, far));
        merge(&mut cfg, ME, DOCS, HOST, out(9, now()));
        assert_eq!(cfg.peers.len(), 1);
    }
}
