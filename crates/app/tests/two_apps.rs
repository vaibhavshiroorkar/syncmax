//! M4 step 4 check: two apps in one process, a "pc" that listens and a
//! "phone" that only dials, pair with a code the pc shows and sync both
//! ways; then the phone syncs through `sync_once`, as its background job
//! does.

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, Offer, StdOpener};

const LIMIT: Duration = Duration::from_secs(30);
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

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

#[test]
fn pc_and_phone_pair_by_code_and_sync_both_ways() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir_pc, dir_phone) = (tmp.path().join("pc"), tmp.path().join("phone"));
    std::fs::create_dir_all(&dir_pc).unwrap();
    std::fs::write(dir_pc.join("from-pc.txt"), b"pc").unwrap();

    let pc = Arc::new(App::open(tmp.path().join("home-pc"), Arc::new(StdOpener)).unwrap());
    let phone = App::open(tmp.path().join("home-phone"), Arc::new(StdOpener)).unwrap();
    assert!(!pc.is_set_up());
    let listen = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    assert!(pc.set_up("pc", Some(listen)).unwrap().listens);
    assert!(!phone.set_up("phone", None).unwrap().listens);
    let added = pc
        .add_folder(dir_pc.to_str().unwrap(), Some("docs"))
        .unwrap();
    assert!(added.peers.is_empty());

    // A second app on the same home is refused: the lock is held.
    assert!(App::open(tmp.path().join("home-pc"), Arc::new(StdOpener)).is_err());
    // A phone does not listen, so it cannot show a code.
    assert!(phone.pair_show(Offer::Give(None), Some(LOOPBACK)).is_err());

    let code = pc.pair_show(Offer::Give(None), Some(LOOPBACK)).unwrap();
    assert!(code.ends_with("/give"), "{code}");
    let waiter = {
        let pc = pc.clone();
        std::thread::spawn(move || pc.pair_wait(LIMIT))
    };
    let joined = phone
        .pair_join(&code, Offer::Take(dir_phone.clone()))
        .unwrap();
    assert_eq!(
        (joined.peer_name.as_str(), joined.folder_name.as_str()),
        ("pc", "docs")
    );
    let shown = waiter.join().unwrap().unwrap();
    assert_eq!(shown.peer_name, "phone");

    pc.start().unwrap();
    phone.start().unwrap();
    wait_until("pc file on the phone", || {
        read(&dir_phone.join("from-pc.txt")).as_deref() == Some(b"pc")
    });
    std::fs::write(dir_phone.join("from-phone.txt"), b"phone").unwrap();
    wait_until("phone file on the pc", || {
        read(&dir_pc.join("from-phone.txt")).as_deref() == Some(b"phone")
    });
    wait_until("both sides show the link", || {
        let linked = |a: &App| a.folders().unwrap()[0].peers.iter().all(|p| p.connected);
        linked(&pc) && linked(&phone)
    });

    // The background job: the phone's daemon is not running; a change made
    // meanwhile goes out in one bounded run.
    assert!(phone.stop().unwrap());
    std::fs::write(dir_phone.join("offline.txt"), b"later").unwrap();
    let r = phone
        .sync_once(Duration::from_secs(60), Duration::from_secs(20))
        .unwrap();
    assert!(r.synced, "{r:?}");
    assert!(!phone.is_running(), "sync_once stops what it started");
    wait_until("the job's change on the pc", || {
        read(&dir_pc.join("offline.txt")).as_deref() == Some(b"later")
    });
    // With the pc gone the job gives up after the connect wait.
    pc.stop().unwrap();
    let r = phone
        .sync_once(Duration::from_secs(60), Duration::from_secs(2))
        .unwrap();
    assert!(!r.synced && r.reason.contains("no paired device"), "{r:?}");
    assert!(r.seconds < 10.0, "{r:?}");

    // A background run leaves a daemon the UI started running.
    phone.start().unwrap();
    phone
        .sync_once(Duration::from_secs(5), Duration::from_secs(1))
        .unwrap();
    assert!(phone.is_running());
    phone.stop().unwrap();
    assert!(!phone.is_running());
}

#[test]
fn sync_once_without_a_shared_folder_ends_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let phone = App::open(tmp.path().join("home"), Arc::new(StdOpener)).unwrap();
    phone.set_up("phone", None).unwrap();
    let r = phone
        .sync_once(Duration::from_secs(5), Duration::from_secs(1))
        .unwrap();
    assert!(r.synced && r.reason.contains("nothing to sync"), "{r:?}");
}
