//! The mass-change guard with the real daemon (ARCHITECTURE rule 5): two
//! apps in one process, a mass delete on one, the user's yes on the other.

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, NoticeKind, Offer, StdOpener};

const LIMIT: Duration = Duration::from_secs(30);
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < LIMIT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The user's files in `dir`, without Syncmax's own folder.
fn count(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|d| {
            d.filter(|e| e.as_ref().unwrap().file_type().unwrap().is_file())
                .count()
        })
        .unwrap_or(0)
}

#[test]
fn a_mass_delete_waits_for_a_yes_and_can_be_undone() {
    let tmp = tempfile::tempdir().unwrap();
    let dir_pc = tmp.path().join("docs");
    let dir_phone = tmp.path().join("phone-docs");
    std::fs::create_dir_all(&dir_pc).unwrap();
    for i in 0..80 {
        std::fs::write(dir_pc.join(format!("f{i:02}.txt")), format!("file {i}")).unwrap();
    }
    let open = |name: &str| App::open(tmp.path().join(name), Arc::new(StdOpener)).unwrap();
    let pc = Arc::new(open("home-pc"));
    let phone = open("home-phone");
    let port = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    pc.set_up("pc", Some(port)).unwrap();
    phone.set_up("phone", None).unwrap();
    assert_eq!(phone.new_notices().unwrap(), []);
    pc.add_folder(dir_pc.to_str().unwrap(), None).unwrap();
    let code = pc.pair_show(Offer::Give(None), Some(LOOPBACK)).unwrap();
    let waiter = {
        let pc = pc.clone();
        std::thread::spawn(move || pc.pair_wait(LIMIT))
    };
    phone
        .pair_join(&code, Offer::Take(dir_phone.clone()))
        .unwrap();
    waiter.join().unwrap().unwrap();
    pc.start().unwrap();
    phone.start().unwrap();
    wait_until("every file on the phone", || count(&dir_phone) == 80);
    let folder = phone.folders().unwrap()[0].id.clone();
    assert!(phone.guarded(&folder, 10).unwrap().is_none());
    assert!(!phone.approve(&folder, 60).unwrap(), "nothing waits");

    for i in 0..60 {
        std::fs::remove_file(dir_pc.join(format!("f{i:02}.txt"))).unwrap();
    }
    wait_until("the guard on the phone holds them all", || {
        phone.folders().unwrap()[0].guard_waiting == Some(60)
    });
    let held = phone.guarded(&folder, 10).unwrap().unwrap();
    assert_eq!((held.deletes, held.edits, held.files.len()), (60, 0, 10));
    assert_eq!(held.files[0], ("f00.txt".to_string(), true));
    wait_until("the notice", || {
        let news = phone.new_notices().unwrap();
        news.iter().any(|n| n.kind == NoticeKind::Approval)
    });
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(count(&dir_phone), 80, "nothing goes before the yes");

    assert!(phone.approve(&folder, held.deletes + held.edits).unwrap());
    wait_until("the approved deletes", || count(&dir_phone) == 20);
    wait_until("the card stops asking", || {
        phone.folders().unwrap()[0].guard_waiting.is_none()
    });

    // Rule 2: the deleted files are in history and come back.
    let kept = phone.history(&folder).unwrap();
    assert_eq!(kept.len(), 60);
    let one = kept.iter().find(|v| v.path == "f07.txt").unwrap();
    phone.restore(&folder, one.id).unwrap();
    assert_eq!(std::fs::read(dir_phone.join("f07.txt")).unwrap(), b"file 7");
    wait_until("the restored file on the pc", || {
        dir_pc.join("f07.txt").exists()
    });
}
