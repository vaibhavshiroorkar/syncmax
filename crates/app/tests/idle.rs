//! Two linked devices with nothing to do write no status (D50), and a
//! "sync now", which waits for a recent one, still ends soon.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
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

#[test]
fn an_idle_folder_writes_no_status_and_sync_now_still_ends() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("pc");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), b"a").unwrap();
    let pc = Arc::new(App::open(tmp.path().join("home-pc"), Arc::new(StdOpener)).unwrap());
    let phone = App::open(tmp.path().join("home-phone"), Arc::new(StdOpener)).unwrap();
    let listen = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    pc.set_up("pc", Some(listen)).unwrap();
    phone.set_up("phone", None).unwrap();
    pc.add_folder(dir.to_str().unwrap(), None).unwrap();
    let code = pc.pair_show(Offer::Give(None), Some(LOOPBACK)).unwrap();
    let waiter = {
        let pc = pc.clone();
        std::thread::spawn(move || pc.pair_wait(LIMIT))
    };
    phone
        .pair_join(&code, Offer::Take(tmp.path().join("phone")))
        .unwrap();
    waiter.join().unwrap().unwrap();
    pc.start().unwrap();
    phone.start().unwrap();
    let done = |a: &App| {
        let f = &a.folders().unwrap()[0];
        f.idle && !f.state.is_empty() && f.peers.iter().all(|p| p.connected && p.caught_up)
    };
    let start = Instant::now();
    while !(done(&pc) && done(&phone) && tmp.path().join("phone").join("a.txt").exists()) {
        assert!(start.elapsed() < LIMIT, "the first sync did not end");
        std::thread::sleep(Duration::from_millis(100));
    }

    // Past the write that says the other device has gone quiet.
    std::thread::sleep(Duration::from_secs(3));
    let mut writes = [BTreeSet::new(), BTreeSet::new()];
    for _ in 0..40 {
        for (seen, a) in writes.iter_mut().zip([&*pc, &phone]) {
            seen.insert(a.folders().unwrap()[0].updated_at);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // The one already there, and at most one regular write since.
    for (seen, name) in writes.iter().zip(["pc", "phone"]) {
        assert!(seen.len() <= 2, "{name}: {} writes in 4 s", seen.len());
    }

    let id = phone.folders().unwrap()[0].id.clone();
    let once = phone
        .sync_folder_now(&id, Duration::from_secs(20), Duration::from_secs(20))
        .unwrap();
    let all = phone
        .sync_once(Duration::from_secs(20), Duration::from_secs(20))
        .unwrap();
    for r in [once, all] {
        assert!(r.synced && r.seconds < 6.0, "{r:?}");
    }
    phone.stop().unwrap();
    pc.stop().unwrap();
}
