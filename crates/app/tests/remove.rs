//! Delete a file on both devices, remove it from one, and download it
//! again (D47), through two real apps on loopback.

use std::fs::File;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, FileItem, FileQuery, Offer, Source, StdOpener};

const LIMIT: Duration = Duration::from_secs(60);
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
/// Long enough for a live folder to send a change several times over.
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

fn item(app: &App, folder: &str, name: &str) -> Option<FileItem> {
    let q = FileQuery::default();
    let page = app.list_files(folder, "", &q, None, 100).unwrap();
    page.items.into_iter().find(|i| i.name == name)
}

fn paths(p: &[&str]) -> Vec<String> {
    p.iter().map(|p| p.to_string()).collect()
}

/// Two linked apps with a.txt and dir/b.txt on both.
fn with_files() -> Pair {
    let p = paired();
    std::fs::create_dir_all(p.dir_pc.join("dir")).unwrap();
    std::fs::write(p.dir_pc.join("a.txt"), b"photo").unwrap();
    std::fs::write(p.dir_pc.join("dir/b.txt"), b"b").unwrap();
    wait_until("the files on the phone", || {
        read(&p.dir_phone.join("a.txt")).is_some() && read(&p.dir_phone.join("dir/b.txt")).is_some()
    });
    wait_until("the lists", || {
        [&p.pc, &p.phone].iter().all(|a| {
            item(a, &p.folder, "a.txt").is_some_and(|i| i.local)
                && item(a, &p.folder, "dir").is_some()
        })
    });
    p
}

#[test]
fn a_file_removed_here_stays_there_and_can_be_downloaded_again() {
    let p = with_files();
    let r = p
        .phone
        .remove_here(&p.folder, &paths(&["a.txt", "dir"]))
        .unwrap();
    assert_eq!((r.files, r.refused), (2, vec![]));
    assert!(!p.dir_phone.join("a.txt").exists() && !p.dir_phone.join("dir").exists());
    std::thread::sleep(QUIET);
    assert_eq!(read(&p.dir_pc.join("a.txt")).unwrap(), b"photo");
    assert_eq!(read(&p.dir_pc.join("dir/b.txt")).unwrap(), b"b");

    // Still listed, as not here.
    let a = item(&p.phone, &p.folder, "a.txt").unwrap();
    assert!(!a.local && a.removed && a.incoming_from.is_none(), "{a:?}");
    assert!(item(&p.phone, &p.folder, "dir").unwrap().removed);
    let e = p.phone.read_file(&p.folder, "a.txt", 10).unwrap_err();
    assert!(e.to_string().contains("not on this device"), "{e}");

    // The pc has the last copy now, so it cannot go.
    let r = p.pc.remove_here(&p.folder, &paths(&["a.txt"])).unwrap();
    assert_eq!((r.files, r.refused.len()), (0, 1), "{r:?}");
    assert!(p.dir_pc.join("a.txt").exists());

    // A new file does not take its name.
    let src = p.tmp.path().join("picked");
    std::fs::write(&src, b"other").unwrap();
    let new = Source {
        name: "A.txt".into(),
        file: File::open(&src).unwrap(),
    };
    let added = p.phone.add_files(&p.folder, "", vec![new]).unwrap();
    assert_eq!(added[0].path, "A (2).txt");

    let n = p
        .phone
        .download_here(&p.folder, &paths(&["a.txt", "dir"]))
        .unwrap();
    assert_eq!(n, 2);
    wait_until("the files again", || {
        read(&p.dir_phone.join("a.txt")).as_deref() == Some(b"photo")
            && read(&p.dir_phone.join("dir/b.txt")).is_some()
    });
    wait_until("the list", || {
        item(&p.phone, &p.folder, "a.txt").is_some_and(|i| i.local && !i.removed)
    });
    assert!(!item(&p.phone, &p.folder, "dir").unwrap().removed);
}

#[test]
fn a_deleted_file_goes_everywhere_and_history_brings_it_back() {
    let p = with_files();
    assert_eq!(
        p.phone
            .delete_files(&p.folder, &paths(&["a.txt", "dir"]))
            .unwrap(),
        2
    );
    wait_until("the delete on the pc", || {
        !p.dir_pc.join("a.txt").exists() && !p.dir_pc.join("dir").exists()
    });
    assert!(item(&p.phone, &p.folder, "a.txt").is_none());
    for app in [&p.pc, &p.phone] {
        assert_eq!(app.history(&p.folder).unwrap().len(), 2);
    }
    let kept = p.phone.history(&p.folder).unwrap();
    let a = kept.iter().find(|v| v.path == "a.txt").unwrap();
    p.phone.restore(&p.folder, a.id).unwrap();
    wait_until("the file back on the pc", || {
        read(&p.dir_pc.join("a.txt")).as_deref() == Some(b"photo")
    });
}

#[test]
fn without_another_device_nothing_is_removed() {
    let p = with_files();
    p.pc.stop().unwrap();
    wait_until("the link to drop", || !linked(&p.phone));
    let e = p
        .phone
        .remove_here(&p.folder, &paths(&["a.txt"]))
        .unwrap_err();
    assert!(e.to_string().contains("Connect another device"), "{e}");
    assert!(p.dir_phone.join("a.txt").exists());
    p.phone.stop().unwrap();
    let e = p
        .phone
        .remove_here(&p.folder, &paths(&["a.txt"]))
        .unwrap_err();
    assert!(e.to_string().contains("Connect another device"), "{e}");
}

/// A file another program holds open stays, and stays a normal file.
#[cfg(windows)]
#[test]
fn a_file_in_use_is_not_removed() {
    use std::os::windows::fs::OpenOptionsExt;
    let p = with_files();
    let held = File::options()
        .read(true)
        .share_mode(1) // FILE_SHARE_READ: no rename, no delete
        .open(p.dir_phone.join("a.txt"))
        .unwrap();
    let r = p.phone.remove_here(&p.folder, &paths(&["a.txt"])).unwrap();
    assert_eq!((r.files, r.refused.len()), (0, 1));
    assert!(r.refused[0].1.contains("could not be removed"), "{r:?}");
    assert!(item(&p.phone, &p.folder, "a.txt").unwrap().local);
    assert!(p.phone.delete_files(&p.folder, &paths(&["a.txt"])).is_err());
    drop(held);
    std::thread::sleep(QUIET);
    assert!(p.dir_pc.join("a.txt").exists() && p.dir_phone.join("a.txt").exists());
    let r = p.phone.remove_here(&p.folder, &paths(&["a.txt"])).unwrap();
    assert_eq!(r.files, 1);
}
