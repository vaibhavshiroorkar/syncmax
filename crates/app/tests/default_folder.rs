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

fn marker(dir: &std::path::Path) -> String {
    std::fs::read_to_string(dir.join(".syncmax").join("folder-id")).unwrap()
}

/// A second folder in the same place would write its marker over the
/// first one's, and the first would stop syncing.
#[test]
fn a_place_that_syncs_already_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Photos");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let app = App::open(tmp.path().join("home"), Arc::new(StdOpener)).unwrap();
    app.set_up("pc", None).unwrap();
    let first = app.add_folder(dir.to_str().unwrap(), None).unwrap();
    let before = marker(&dir);

    let other_spelling = dir.join("sub").join("..");
    for place in [&dir, &other_spelling] {
        let err = app
            .add_folder(place.to_str().unwrap(), Some("Again"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("already syncs here, as \"Photos\""), "{err}");
    }
    assert_eq!(marker(&dir), before);
    assert_eq!(app.folders().unwrap().len(), 1);

    // Once removed, the place is free again.
    app.remove_folder(&first.id).unwrap();
    app.add_folder(dir.to_str().unwrap(), None).unwrap();
}

/// Refused before the code is used, so the other device records nothing
/// and the same code still works for another place.
#[test]
fn a_shared_folder_is_not_taken_into_one_that_syncs() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir_pc, mine) = (tmp.path().join("pc-docs"), tmp.path().join("mine"));
    std::fs::create_dir_all(&dir_pc).unwrap();
    std::fs::create_dir_all(&mine).unwrap();
    let pc = Arc::new(App::open(tmp.path().join("home-pc"), Arc::new(StdOpener)).unwrap());
    let phone = App::open(tmp.path().join("home-phone"), Arc::new(StdOpener)).unwrap();
    let listen = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    pc.set_up("pc", Some(listen)).unwrap();
    phone.set_up("phone", None).unwrap();
    pc.add_folder(dir_pc.to_str().unwrap(), Some("Shared"))
        .unwrap();
    phone.add_folder(mine.to_str().unwrap(), None).unwrap();
    let before = marker(&mine);

    let code = pc.pair_show(Offer::Give(None), Some(LOOPBACK)).unwrap();
    let waiter = {
        let pc = pc.clone();
        std::thread::spawn(move || pc.pair_wait(LIMIT))
    };
    let err = phone
        .pair_join(&code, Offer::Take(mine.clone()))
        .unwrap_err()
        .to_string();
    assert!(err.contains("already syncs here, as \"mine\""), "{err}");
    assert_eq!(marker(&mine), before);

    let free = tmp.path().join("free");
    phone.pair_join(&code, Offer::Take(free)).unwrap();
    waiter.join().unwrap().unwrap();
    assert_eq!(phone.folders().unwrap().len(), 2);

    // The device that shows the code is told before it shows one.
    let err = pc
        .pair_show(Offer::Take(dir_pc.clone()), Some(LOOPBACK))
        .unwrap_err()
        .to_string();
    assert!(err.contains("already syncs here, as \"Shared\""), "{err}");
}

/// The PC shows a code that asks for a folder, and the phone picks which
/// of its own to share (D59). After that they sync both ways.
#[test]
fn a_pc_gets_a_folder_from_a_phone() {
    let tmp = tempfile::tempdir().unwrap();
    let (camera, notes) = (tmp.path().join("Camera"), tmp.path().join("Notes"));
    for dir in [&camera, &notes] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(camera.join("a.jpg"), b"photo").unwrap();
    let parent = tmp.path().join("pc").join("Syncmax");
    let pc = Arc::new(App::open(tmp.path().join("home-pc"), Arc::new(StdOpener)).unwrap());
    let phone = App::open(tmp.path().join("home-phone"), Arc::new(StdOpener)).unwrap();
    let listen = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    pc.set_up("pc", Some(listen)).unwrap();
    phone.set_up("phone", None).unwrap();
    phone.add_folder(camera.to_str().unwrap(), None).unwrap();
    phone.add_folder(notes.to_str().unwrap(), None).unwrap();

    // The PC has no folder yet.
    let code = pc
        .pair_show(Offer::TakeInto(parent.clone()), Some(LOOPBACK))
        .unwrap();
    assert!(!syncmax_app::code_gives(&code).unwrap());
    let waiter = {
        let pc = pc.clone();
        std::thread::spawn(move || pc.pair_wait(LIMIT))
    };
    // Two folders, and none named: nothing is shared by a guess.
    let err = phone.pair_join(&code, Offer::Give(None)).unwrap_err();
    assert!(err.to_string().contains("name the folder"), "{err}");
    let out = phone
        .pair_join(&code, Offer::Give(Some("Camera".into())))
        .unwrap();
    assert_eq!(out.folder_name, "Camera");
    waiter.join().unwrap().unwrap();
    let folders = pc.folders().unwrap();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].location, parent.join("Camera").to_str().unwrap());

    pc.start().unwrap();
    phone.start().unwrap();
    wait_for(&parent.join("Camera").join("a.jpg"), b"photo");
    std::fs::write(parent.join("Camera").join("b.jpg"), b"from the pc").unwrap();
    wait_for(&camera.join("b.jpg"), b"from the pc");

    // Both logs tell it, from the pairing on (D60).
    let q = syncmax_app::ActivityQuery {
        limit: 10,
        ..Default::default()
    };
    for (app, other) in [(&*pc, "phone"), (&phone, "pc")] {
        let id = &app.folders().unwrap()[0].id;
        let log = app.activity(id, q.clone()).unwrap();
        let line = |action: &str, path: &str| {
            let hit = log.iter().find(|a| a.action == action && a.path == path);
            hit.map(|a| (a.device.clone(), a.here))
        };
        assert_eq!(line("paired", ""), Some((other.into(), false)));
        let (a, b) = (line("added", "a.jpg"), line("added", "b.jpg"));
        assert_eq!(a.unwrap().1, other == "pc", "the phone had it");
        assert_eq!(b.unwrap().1, other == "phone", "the PC added it");
    }
}

fn wait_for(path: &std::path::Path, bytes: &[u8]) {
    let end = std::time::Instant::now() + LIMIT;
    while std::fs::read(path).ok().as_deref() != Some(bytes) {
        assert!(
            std::time::Instant::now() < end,
            "{} did not come",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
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
