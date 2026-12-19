//! D26: new folders default to `<parent>/<name>`. Adding one makes the
//! folder; taking one in pairing names it after the shared folder and never
//! mixes it with files already there.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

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
fn add_folder_in_makes_the_folder_under_the_parent() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join("Documents").join("Syncmax");
    let app = App::open(tmp.path().join("home"), Arc::new(StdOpener)).unwrap();
    app.set_up("pc", None).unwrap();

    let f = app.add_folder_in(&parent, "Notes").unwrap();
    assert_eq!(f.name, "Notes");
    assert_eq!(f.location, parent.join("Notes").to_str().unwrap());
    assert!(parent.join("Notes").is_dir());

    // A taken name or a bad one is refused, and nothing is made.
    let err = app.add_folder_in(&parent, "Notes").unwrap_err().to_string();
    assert!(err.contains("already syncs"), "{err}");
    let err = app.add_folder_in(&parent, "a:b").unwrap_err().to_string();
    assert!(err.contains("cannot be a folder name"), "{err}");
    assert!(!parent.join("a:b").exists());
    assert_eq!(app.folders().unwrap().len(), 1);
}

#[test]
fn a_taken_folder_goes_under_the_parent_by_its_name() {
    let tmp = tempfile::tempdir().unwrap();
    let dir_pc = tmp.path().join("pc-docs");
    std::fs::create_dir_all(&dir_pc).unwrap();
    std::fs::write(dir_pc.join("from-pc.txt"), b"pc").unwrap();
    let parent = tmp.path().join("laptop").join("Syncmax");
    // Files already in a folder of the same name stay apart.
    std::fs::create_dir_all(parent.join("Shared")).unwrap();
    std::fs::write(parent.join("Shared").join("mine.txt"), b"mine").unwrap();

    let pc = Arc::new(App::open(tmp.path().join("home-pc"), Arc::new(StdOpener)).unwrap());
    let laptop = App::open(tmp.path().join("home-laptop"), Arc::new(StdOpener)).unwrap();
    let listen = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    pc.set_up("pc", Some(listen)).unwrap();
    laptop.set_up("laptop", None).unwrap();
    pc.add_folder(dir_pc.to_str().unwrap(), Some("Shared"))
        .unwrap();

    let code = pc.pair_show(Offer::Give(None), Some(LOOPBACK)).unwrap();
    let waiter = {
        let pc = pc.clone();
        std::thread::spawn(move || pc.pair_wait(LIMIT))
    };
    let joined = laptop
        .pair_join(&code, Offer::TakeInto(parent.clone()))
        .unwrap();
    waiter.join().unwrap().unwrap();
    assert_eq!(joined.folder_name, "Shared");

    let want = parent.join("Shared (2)");
    let f = &laptop.folders().unwrap()[0];
    assert_eq!(f.location, want.to_str().unwrap());
    assert!(want.is_dir());
    assert_eq!(
        std::fs::read(parent.join("Shared").join("mine.txt")).unwrap(),
        b"mine"
    );
}
