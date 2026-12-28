//! Pausing a folder (D25, docs/plans/folder-options.md step 1): a paused
//! folder neither sends nor applies changes, "sync now" runs it once and
//! leaves it paused, the setting survives a restart, a pause in the middle
//! of a transfer leaves no partial file, and resuming catches up.

use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, FileQuery, Offer, StdOpener};

const LIMIT: Duration = Duration::from_secs(60);
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
/// Long enough for a live folder to send a small file several times over
/// on loopback (settle 300 ms, then a scan and one round trip).
const QUIET: Duration = Duration::from_secs(3);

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

/// A pc sharing folder "docs" with a phone, both running and linked.
fn paired() -> Pair {
    let tmp = tempfile::tempdir().unwrap();
    let (dir_pc, dir_phone) = (tmp.path().join("pc"), tmp.path().join("phone"));
    std::fs::create_dir_all(&dir_pc).unwrap();
    let pc = Arc::new(App::open(tmp.path().join("home-pc"), Arc::new(StdOpener)).unwrap());
    let phone = App::open(tmp.path().join("home-phone"), Arc::new(StdOpener)).unwrap();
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

#[test]
fn a_paused_folder_neither_sends_nor_applies_and_catches_up() {
    let Pair {
        tmp,
        pc,
        phone,
        folder,
        dir_pc,
        dir_phone,
    } = paired();

    pc.set_paused(&folder, true).unwrap();
    assert!(pc.folders().unwrap()[0].paused);
    // The pc drops the folder's links and refuses the phone's redials.
    wait_until("the pc to drop the link", || !linked(&pc));
    std::fs::write(dir_pc.join("from-pc.txt"), b"pc").unwrap();
    std::fs::write(dir_phone.join("from-phone.txt"), b"phone").unwrap();
    std::thread::sleep(QUIET);
    assert!(!dir_phone.join("from-pc.txt").exists(), "a paused pc sent");
    assert!(
        !dir_pc.join("from-phone.txt").exists(),
        "a paused pc applied"
    );
    assert!(!linked(&pc), "a paused folder took a link");

    // "Sync now" on the paused folder: one sync, then paused again.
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
    let f = &pc.folders().unwrap()[0];
    assert!(f.paused && !f.syncing_once, "{f:?}");
    assert!(pc.is_running(), "sync now leaves the daemon running");
    wait_until("the pc to drop the link again", || !linked(&pc));
    std::fs::write(dir_phone.join("after-once.txt"), b"later").unwrap();
    std::thread::sleep(QUIET);
    assert!(!dir_pc.join("after-once.txt").exists(), "paused again");

    // The setting survives a restart of the app.
    let home_pc = pc.home().to_path_buf();
    drop(pc);
    let pc = App::open(&home_pc, Arc::new(StdOpener)).unwrap();
    assert!(pc.folders().unwrap()[0].paused);
    pc.start().unwrap();
    std::thread::sleep(QUIET);
    assert!(
        !dir_pc.join("after-once.txt").exists(),
        "paused after restart"
    );
    assert!(!linked(&pc));

    // The phone's background job leaves a folder alone when the phone
    // paused it.
    phone.set_paused(&folder, true).unwrap();
    let r = phone
        .sync_once(Duration::from_secs(5), Duration::from_secs(1))
        .unwrap();
    assert!(r.synced && r.reason.contains("paused"), "{r:?}");
    phone.set_all_paused(false).unwrap();

    // Resume all: what waited goes across, and live sync is back.
    pc.set_all_paused(false).unwrap();
    assert!(!pc.folders().unwrap()[0].paused);
    wait_until("the waiting change on the pc", || {
        read(&dir_pc.join("after-once.txt")).as_deref() == Some(b"later")
    });
    std::fs::write(dir_pc.join("live.txt"), b"live").unwrap();
    wait_until("a live change on the phone", || {
        read(&dir_phone.join("live.txt")).as_deref() == Some(b"live")
    });
    drop((pc, phone, tmp));
}

#[test]
fn a_pause_in_the_middle_of_a_transfer_leaves_no_partial_file() {
    let Pair {
        tmp,
        pc,
        phone,
        folder,
        dir_pc,
        dir_phone,
    } = paired();
    // Big enough that a debug build is still fetching when the pause lands.
    let big = noise(7, 64 << 20);
    std::fs::write(dir_phone.join("big.bin"), &big).unwrap();
    wait_until("the pc to start fetching", || {
        let f = &pc.folders().unwrap()[0];
        f.needs > 0 || f.in_flight > 0
    });
    pc.set_paused(&folder, true).unwrap();
    wait_until("the pc to drop the link", || !linked(&pc));
    // As after a crash: the file is whole or absent, never partial.
    for _ in 0..3 {
        if let Some(got) = read(&dir_pc.join("big.bin")) {
            assert!(got == big, "a partial big.bin at the path");
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    pc.set_paused(&folder, false).unwrap();
    wait_until("big.bin whole on the pc", || {
        read(&dir_pc.join("big.bin")).is_some_and(|b| b == big)
    });
    drop((pc, phone, tmp));
}

/// D45: while a new file comes in, the files list shows it as not here yet,
/// with how much of it is, and the folder's `state` changes once it is.
#[test]
fn a_file_on_its_way_is_listed_until_it_is_here() {
    let Pair {
        tmp: _tmp,
        pc: _pc,
        phone,
        folder,
        dir_pc,
        dir_phone: _,
    } = paired();
    let list = || {
        phone
            .list_files(&folder, "", &FileQuery::default(), None, 10)
            .unwrap()
            .items
    };
    wait_until("the first status", || {
        !phone.folders().unwrap()[0].state.is_empty()
    });
    let before = phone.folders().unwrap()[0].state.clone();

    let big = noise(7, 200 << 20);
    std::fs::write(dir_pc.join("big.bin"), &big).unwrap();
    let mut seen = Vec::new();
    wait_until("the file to arrive", || {
        // Once without the pause of wait_until, to see more of it.
        let items = list();
        let Some(f) = items.first() else { return false };
        assert_eq!((f.name.as_str(), f.size), ("big.bin", big.len() as u64));
        if !f.local {
            assert_eq!(f.incoming_from.as_deref(), Some("pc"));
            seen.push(f.percent);
        }
        f.local
    });
    assert!(!seen.is_empty(), "never listed on its way");
    let known: Vec<u8> = seen.iter().copied().flatten().collect();
    assert!(known.is_sorted(), "went backwards: {seen:?}");
    assert!(known.iter().any(|p| (1..100).contains(p)), "{seen:?}");
    wait_until("the new state", || {
        phone.folders().unwrap()[0].state != before
    });
    let f = &list()[0];
    assert!(f.local && f.percent.is_none() && f.incoming_from.is_none());
}
