//! Ignore patterns (D28) with real files and two paired apps: ignored
//! files stay where they are, and a directory delete from the other side
//! leaves a directory that still holds ignored files.

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, FileQuery, IgnoreSettings, Offer, StdOpener};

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

fn write(p: &Path, data: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn settings(patterns: &[&str]) -> IgnoreSettings {
    IgnoreSettings {
        patterns: patterns.iter().map(|p| p.to_string()).collect(),
        defaults: true,
    }
}

#[test]
fn ignored_files_stay_local_and_keep_their_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir_pc, dir_phone) = (tmp.path().join("pc"), tmp.path().join("phone"));
    write(&dir_pc.join("keep/d.txt"), b"shared");
    write(&dir_pc.join("keep/x.tmp"), b"scratch");
    write(&dir_pc.join("build/out/o.o"), b"object");
    write(&dir_pc.join("Thumbs.db"), b"thumbnails");

    let pc = Arc::new(App::open(tmp.path().join("home-pc"), Arc::new(StdOpener)).unwrap());
    let phone = App::open(tmp.path().join("home-phone"), Arc::new(StdOpener)).unwrap();
    let listen = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    pc.set_up("pc", Some(listen)).unwrap();
    phone.set_up("phone", None).unwrap();
    let folder = pc
        .add_folder(dir_pc.to_str().unwrap(), Some("docs"))
        .unwrap()
        .id;
    // Set while the daemon is stopped; read back from the index.
    assert_eq!(pc.folders().unwrap()[0].ignore, IgnoreSettings::default());
    assert!(pc.set_ignores(&folder, settings(&["[z-a"])).is_err());
    pc.set_ignores(&folder, settings(&["*.tmp", "build/"]))
        .unwrap();
    assert_eq!(
        pc.folders().unwrap()[0].ignore.patterns,
        ["*.tmp", "build/"]
    );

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
    wait_until("the shared file on the phone", || {
        dir_phone.join("keep/d.txt").exists()
    });
    wait_until("the pc counts what it left out", || {
        pc.folders().unwrap()[0].ignored == 3
    });
    assert!(!dir_phone.join("keep/x.tmp").exists());
    assert!(!dir_phone.join("build").exists());
    assert!(!dir_phone.join("Thumbs.db").exists());

    // The phone deletes the whole directory; the pc keeps the directory
    // with its ignored file, and the shared file goes to history.
    std::fs::remove_dir_all(dir_phone.join("keep")).unwrap();
    wait_until("the delete on the pc", || {
        !dir_pc.join("keep/d.txt").exists()
    });
    assert_eq!(
        std::fs::read(dir_pc.join("keep/x.tmp")).unwrap(),
        b"scratch"
    );
    let h = pc.history(&folder).unwrap();
    assert!(h.iter().any(|v| v.path == "keep/d.txt"), "{h:?}");
    assert!(
        pc.list_files(&folder, "", &FileQuery::default(), None, 10)
            .unwrap()
            .items
            .iter()
            .all(|i| i.name != "build"),
        "the files list shows nothing for ignored paths"
    );
    pc.stop().unwrap();
    phone.stop().unwrap();
    assert_eq!(
        pc.folders().unwrap()[0].ignore.patterns,
        ["*.tmp", "build/"]
    );
}
