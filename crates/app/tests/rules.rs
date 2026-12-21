//! Network and power rules per folder (D29, docs/plans/folder-options.md
//! row 3b): a folder whose rule is unmet waits as a paused folder does,
//! says why, and catches up on its own once the rule is met. A rule that
//! breaks in the middle of a transfer leaves no partial file, as a pause
//! or a crash would.

use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, Facts, Offer, Rules, StdOpener, Wait};

const LIMIT: Duration = Duration::from_secs(60);
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
/// Long enough for a live folder to send a small file several times over
/// on loopback (settle 300 ms, then a scan and one round trip).
const QUIET: Duration = Duration::from_secs(3);

const HOME_WIFI: Facts = Facts {
    mobile_data: false,
    metered: false,
    on_battery: false,
};
const HOTSPOT: Facts = Facts {
    mobile_data: false,
    metered: true,
    on_battery: false,
};
const MOBILE_DATA: Facts = Facts {
    mobile_data: true,
    metered: true,
    on_battery: false,
};

fn free_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < LIMIT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn read(p: &Path) -> Option<Vec<u8>> {
    std::fs::read(p).ok()
}

/// Bytes that do not compress or repeat, so a transfer takes a while.
fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

struct Pair {
    tmp: tempfile::TempDir,
    pc: App,
    phone: App,
    folder: String,
    dir_pc: PathBuf,
    dir_phone: PathBuf,
}

/// Pairing closes and rebinds the chosen port. Hold this while pairing,
/// so no other test picks the same port during that gap.
fn pairing_lock() -> std::sync::MutexGuard<'static, ()> {
    static PAIRING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    PAIRING.lock().unwrap_or_else(|e| e.into_inner())
}

/// A pc sharing folder "docs" with a phone, both on home Wi-Fi, running
/// and linked.
fn paired() -> Pair {
    let _pairing = pairing_lock();
    let tmp = tempfile::tempdir().unwrap();
    let (dir_pc, dir_phone) = (tmp.path().join("pc"), tmp.path().join("phone"));
    std::fs::create_dir_all(&dir_pc).unwrap();
    let pc = Arc::new(App::open(tmp.path().join("home-pc"), Arc::new(StdOpener)).unwrap());
    let phone = App::open(tmp.path().join("home-phone"), Arc::new(StdOpener)).unwrap();
    pc.set_conditions(HOME_WIFI);
    phone.set_conditions(HOME_WIFI);
    let listen = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    pc.set_up("pc", Some(listen)).unwrap();
    phone.set_up("phone", None).unwrap();
    let folder = pc
        .add_folder(dir_pc.to_str().unwrap(), Some("docs"))
        .unwrap()
        .id;
    let code = pc.pair_show(Offer::Give(None), Some(LOOPBACK)).unwrap();
    let waiter = {
        let pc = pc.clone();
        std::thread::spawn(move || pc.pair_wait(LIMIT))
    };
    phone
        .pair_join(&code, Offer::Take(dir_phone.clone()))
        .unwrap();
    waiter.join().unwrap().unwrap();
    let pc = Arc::into_inner(pc).expect("the waiter is done");
    pc.start().unwrap();
    phone.start().unwrap();
    let p = Pair {
        tmp,
        pc,
        phone,
        folder,
        dir_pc,
        dir_phone,
    };
    wait_until("the link", || linked(&p.pc) && linked(&p.phone));
    p
}

fn linked(a: &App) -> bool {
    a.folders().unwrap()[0].peers.iter().all(|p| p.connected)
}

fn waiting(a: &App) -> Vec<Wait> {
    a.folders().unwrap()[0].waiting.clone()
}

#[test]
fn a_folder_waits_while_a_rule_is_unmet_and_catches_up() {
    let Pair {
        tmp,
        pc,
        phone,
        folder,
        dir_pc,
        dir_phone,
    } = paired();
    // Off by default on a PC: a metered network changes nothing yet.
    assert_eq!(pc.folders().unwrap()[0].rules, Rules::default());
    pc.set_conditions(HOTSPOT);
    assert!(waiting(&pc).is_empty());

    let no_metered = Rules {
        no_metered: true,
        ..Rules::default()
    };
    pc.set_rules(&folder, no_metered).unwrap();
    let f = &pc.folders().unwrap()[0];
    assert_eq!(
        (f.rules, f.waiting.clone()),
        (no_metered, vec![Wait::Unmetered])
    );
    assert!(!f.paused, "waiting is not the user's pause");
    wait_until("the pc to drop the link", || !linked(&pc));
    std::fs::write(dir_pc.join("from-pc.txt"), b"pc").unwrap();
    std::fs::write(dir_phone.join("from-phone.txt"), b"phone").unwrap();
    std::thread::sleep(QUIET);
    assert!(!dir_phone.join("from-pc.txt").exists(), "a waiting pc sent");
    assert!(
        !dir_pc.join("from-phone.txt").exists(),
        "a waiting pc applied"
    );
    assert!(!linked(&pc), "a waiting folder took a link");

    // "Sync now" is the user's explicit ask: it runs once despite the rule
    // and leaves the folder waiting.
    let r = pc
        .sync_folder_now(&folder, Duration::from_secs(60), Duration::from_secs(20))
        .unwrap();
    assert!(r.synced, "{r:?}");
    assert_eq!(
        read(&dir_phone.join("from-pc.txt")).as_deref(),
        Some(&b"pc"[..])
    );
    assert_eq!(
        read(&dir_pc.join("from-phone.txt")).as_deref(),
        Some(&b"phone"[..])
    );
    assert_eq!(waiting(&pc), vec![Wait::Unmetered]);
    wait_until("the pc to drop the link again", || !linked(&pc));
    std::fs::write(dir_phone.join("later.txt"), b"later").unwrap();

    // The rules survive a restart. Until the OS has answered, a folder
    // with a rule waits: it cannot tell a hotspot from home Wi-Fi yet.
    let home_pc = pc.home().to_path_buf();
    drop(pc);
    let pc = App::open(&home_pc, Arc::new(StdOpener)).unwrap();
    assert_eq!(pc.folders().unwrap()[0].rules, no_metered);
    assert_eq!(waiting(&pc), vec![Wait::Checking]);
    pc.start().unwrap();
    std::thread::sleep(QUIET);
    assert!(
        !dir_pc.join("later.txt").exists(),
        "synced before the OS answered"
    );
    pc.set_conditions(HOTSPOT);
    std::thread::sleep(QUIET);
    assert!(!dir_pc.join("later.txt").exists(), "synced on a hotspot");
    assert!(!linked(&pc));

    // Home Wi-Fi again: the folder resumes on its own and catches up.
    pc.set_conditions(HOME_WIFI);
    assert!(waiting(&pc).is_empty());
    wait_until("the waiting change on the pc", || {
        read(&dir_pc.join("later.txt")).as_deref() == Some(b"later")
    });
    std::fs::write(dir_pc.join("live.txt"), b"live").unwrap();
    wait_until("a live change on the phone", || {
        read(&dir_phone.join("live.txt")).as_deref() == Some(b"live")
    });

    // Turning the rule off ends the wait at once, on any network.
    pc.set_conditions(MOBILE_DATA);
    assert_eq!(waiting(&pc), vec![Wait::Unmetered]);
    pc.set_rules(&folder, Rules::default()).unwrap();
    assert!(waiting(&pc).is_empty());
    drop((pc, phone, tmp));
}

#[test]
fn the_background_job_leaves_a_waiting_folder_alone() {
    let Pair {
        tmp,
        pc,
        phone,
        folder,
        dir_pc,
        dir_phone,
    } = paired();
    let rules = Rules {
        no_mobile_data: true,
        only_charging: true,
        ..Rules::default()
    };
    phone.set_rules(&folder, rules).unwrap();
    // The job needs what every live folder needs, so WorkManager does not
    // wake it for nothing.
    assert_eq!(phone.background_rules().unwrap(), rules);
    phone.stop().unwrap();
    phone.set_conditions(Facts {
        on_battery: true,
        ..MOBILE_DATA
    });
    assert_eq!(waiting(&phone), vec![Wait::Wifi, Wait::Charging]);
    std::fs::write(dir_pc.join("from-pc.txt"), b"pc").unwrap();
    let r = phone
        .sync_once(Duration::from_secs(5), Duration::from_secs(1))
        .unwrap();
    assert!(r.synced && r.reason.contains("waiting"), "{r:?}");
    assert!(
        !dir_phone.join("from-pc.txt").exists(),
        "synced on mobile data"
    );

    // A metered Wi-Fi is not mobile data: only charging is missing now.
    phone.set_conditions(Facts {
        on_battery: true,
        ..HOTSPOT
    });
    assert_eq!(waiting(&phone), vec![Wait::Charging]);

    // On Wi-Fi and plugged in: the job syncs.
    phone.set_conditions(HOTSPOT);
    let r = phone
        .sync_once(Duration::from_secs(60), Duration::from_secs(20))
        .unwrap();
    assert!(r.synced, "{r:?}");
    assert_eq!(
        read(&dir_phone.join("from-pc.txt")).as_deref(),
        Some(&b"pc"[..])
    );
    drop((pc, phone, tmp));
}

#[test]
fn a_rule_that_breaks_in_the_middle_of_a_transfer_leaves_no_partial_file() {
    let Pair {
        tmp,
        pc,
        phone,
        folder,
        dir_pc,
        dir_phone,
    } = paired();
    let only_charging = Rules {
        only_charging: true,
        ..Rules::default()
    };
    // The rule is met: plugged in.
    phone.set_rules(&folder, only_charging).unwrap();
    assert!(waiting(&phone).is_empty());
    // Big enough that a debug build is still fetching when the plug comes
    // out.
    let big = noise(11, 64 << 20);
    std::fs::write(dir_pc.join("big.bin"), &big).unwrap();
    wait_until("the phone to start fetching", || {
        let f = &phone.folders().unwrap()[0];
        f.needs > 0 || f.in_flight > 0
    });
    phone.set_conditions(Facts {
        on_battery: true,
        ..HOME_WIFI
    });
    wait_until("the phone to drop the link", || !linked(&phone));
    assert_eq!(waiting(&phone), vec![Wait::Charging]);
    // As after a crash: the file is whole or absent, never partial.
    for _ in 0..3 {
        if let Some(got) = read(&dir_phone.join("big.bin")) {
            assert!(got == big, "a partial big.bin at the path");
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    phone.set_conditions(HOME_WIFI);
    wait_until("big.bin whole on the phone", || {
        read(&dir_phone.join("big.bin")).is_some_and(|b| b == big)
    });
    drop((pc, phone, tmp));
}

#[test]
fn management_keeps_files_and_tracks_the_peer_across_restarts() {
    let p = paired();
    let file = p.dir_pc.join("keep.txt");
    std::fs::write(&file, "original").unwrap();
    wait_until("first copy", || p.dir_phone.join("keep.txt").exists());
    p.pc.stop().unwrap();
    let peer = p.pc.folders().unwrap().remove(0).peers.remove(0);
    assert!(!peer.connected);
    assert!(peer.last_seen > 0);
    p.pc.start().unwrap();
    p.pc.rename_folder(&p.folder, " Work ").unwrap();
    let f = p.pc.folders().unwrap().remove(0);
    assert_eq!(f.name, "Work");
    assert_eq!(f.id, p.folder);
    assert!(f.peers[0].last_seen >= peer.last_seen);
    assert_eq!(p.phone.folders().unwrap()[0].name, "docs");
    std::fs::write(&file, "changed").unwrap();
    wait_until("copy after rename", || {
        read(&p.dir_phone.join("keep.txt")).as_deref() == Some(b"changed")
    });
    p.pc.remove_folder(&p.folder).unwrap();
    assert!(p.pc.is_running());
    assert!(p.pc.folders().unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(file).unwrap(), "changed");
    assert_eq!(
        std::fs::read_to_string(p.dir_phone.join("keep.txt")).unwrap(),
        "changed"
    );
    assert!(p.pc.remove_folder(&p.folder).is_err());
}

#[test]
fn management_rejects_ambiguous_labels_and_unknown_ids() {
    let p = paired();
    p.pc.stop().unwrap();
    let other = p.pc.add_folder_in(p.tmp.path(), "other").unwrap();
    let home = syncmax_daemon::config::Home(p.pc.home().to_owned());
    let mut cfg = home.load().unwrap();
    cfg.peers[0].folders.push(other.id.clone());
    for folders in [
        vec![other.id.clone()],
        vec![p.folder.clone(), other.id.clone()],
    ] {
        cfg.clouds.push(syncmax_daemon::config::CloudConf {
            name: format!("store{}", folders.len()),
            scheme: "fs".into(),
            options: Default::default(),
            folders,
            gc: false,
        });
    }
    home.save(&cfg).unwrap();
    for name in [" ", "other", "bad\nlabel", "../path"] {
        assert!(p.pc.rename_folder(&p.folder, name).is_err());
    }
    assert!(p.pc.rename_folder("missing", "new").is_err());
    p.pc.remove_folder(&other.id).unwrap();
    let cfg = home.load().unwrap();
    assert_eq!(cfg.peers[0].folders, std::slice::from_ref(&p.folder));
    assert_eq!(cfg.clouds.len(), 1);
    assert_eq!(cfg.clouds[0].folders, std::slice::from_ref(&p.folder));
    let folders = p.pc.folders().unwrap();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].name, "docs");
    assert_eq!(folders[0].peers.len(), 1);
}

/// Joining a folder again after removing it here starts from a fresh
/// index. The old one still lists every file, so a scan of a new, empty
/// location would read them all as deleted and send those deletes on.
#[test]
fn rejoining_a_removed_folder_in_a_new_place_deletes_nothing() {
    let p = paired();
    std::fs::write(p.dir_pc.join("keep.txt"), "original").unwrap();
    wait_until("first copy", || p.dir_phone.join("keep.txt").exists());
    p.phone.remove_folder(&p.folder).unwrap();
    assert!(p.phone.folders().unwrap().is_empty());

    let again = p.tmp.path().join("phone-again");
    {
        let _pairing = pairing_lock();
        let code = p.pc.pair_show(Offer::Give(None), Some(LOOPBACK)).unwrap();
        std::thread::scope(|s| {
            let waiter = s.spawn(|| p.pc.pair_wait(LIMIT));
            p.phone
                .pair_join(&code, Offer::Take(again.clone()))
                .unwrap();
            waiter.join().unwrap().unwrap();
        });
    }
    p.pc.start().unwrap();
    p.phone.start().unwrap();
    wait_until("the copy in the new place", || {
        read(&again.join("keep.txt")).as_deref() == Some(b"original")
    });
    std::thread::sleep(QUIET);
    assert_eq!(
        read(&p.dir_pc.join("keep.txt")).as_deref(),
        Some(&b"original"[..]),
        "the pc lost a file when the phone joined again"
    );
    assert_eq!(
        read(&again.join("keep.txt")).as_deref(),
        Some(&b"original"[..])
    );
    // The first place keeps its copy too: removal never touches files.
    assert!(p.dir_phone.join("keep.txt").exists());
    // The old index was moved, not deleted.
    let removed = std::fs::read_dir(p.phone.home().join("removed"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(removed.len(), 1);
    assert!(removed[0].join(format!("{}.db", p.folder)).exists());
}
