//! Rename, move and new folders (D52), through two real apps on loopback.

use std::fs::File;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, FileItem, FileQuery, Offer, StdOpener};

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
    _tmp: tempfile::TempDir,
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
        _tmp: tmp,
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

fn names(app: &App, folder: &str, dir: &str) -> Vec<(String, bool)> {
    let q = FileQuery::default();
    let page = app.list_files(folder, dir, &q, None, 100).unwrap();
    page.items.into_iter().map(|i| (i.name, i.empty)).collect()
}

fn why<T: std::fmt::Debug>(r: syncmax_app::Result<T>) -> String {
    r.unwrap_err().to_string()
}

#[test]
fn a_rename_reaches_the_other_device_and_a_wrong_name_does_not() {
    let p = with_files();
    let rename = |path: &str, name: &str| p.phone.rename_item(&p.folder, path, name);
    assert!(why(rename("a.txt", "A.txt")).contains("capital letters"));
    assert!(why(rename("a.txt", "x/y")).contains("cannot contain"));
    assert!(why(rename("a.txt", "  ")).contains("Type a name"));
    assert!(why(rename("a.txt", "what?.txt")).contains("name cannot be used"));
    assert!(why(rename("gone.txt", "b.txt")).contains("no longer"));
    assert_eq!(rename("a.txt", "a.txt").unwrap(), "a.txt");
    // A taken name gets a number (D58).
    assert_eq!(rename("a.txt", "DIR").unwrap(), "DIR (2)");
    assert_eq!(rename("DIR (2)", " letter.txt ").unwrap(), "letter.txt");
    rename("dir", "Trip").unwrap();
    // In the list at once, without a scan.
    let want = [
        ("Trip".to_string(), false),
        ("letter.txt".to_string(), false),
    ];
    assert_eq!(names(&p.phone, &p.folder, ""), want);
    wait_until("the new names on the pc", || {
        read(&p.dir_pc.join("letter.txt")).as_deref() == Some(b"photo")
            && read(&p.dir_pc.join("Trip/b.txt")).as_deref() == Some(b"b")
            && !p.dir_pc.join("a.txt").exists()
            && !p.dir_pc.join("dir").exists()
    });
    // Nothing was replaced here, so only the pc kept copies.
    assert_eq!(p.phone.history(&p.folder).unwrap().len(), 0);
}

#[test]
fn a_new_folder_is_listed_filled_and_deleted() {
    let p = with_files();
    let make = |dir: &str, name: &str| p.pc.make_dir(&p.folder, dir, name);
    assert_eq!(make("", "2026").unwrap(), "2026");
    assert_eq!(make("2026", "May").unwrap(), "2026/May");
    assert_eq!(make("", "Dir").unwrap(), "Dir (2)");
    p.pc.delete_files(&p.folder, &paths(&["Dir (2)"])).unwrap();
    assert!(names(&p.pc, &p.folder, "").contains(&("2026".into(), true)));
    assert_eq!(names(&p.pc, &p.folder, "2026"), [("May".into(), true)]);
    let tree = p.pc.list_dirs(&p.folder, &paths(&["", "2026"])).unwrap();
    let rows = tree.iter().flatten().map(|d| (d.path.as_str(), d.has_dirs));
    let expected = [("2026", true), ("dir", false), ("2026/May", false)];
    assert_eq!(rows.collect::<Vec<_>>(), expected);

    // The phone has them too (D57), and nobody has a file for them.
    wait_until("the empty folders on the phone", || {
        p.dir_phone.join("2026/May").is_dir()
    });
    assert_eq!(names(&p.phone, &p.folder, "2026"), [("May".into(), true)]);
    assert_eq!(
        std::fs::read_dir(p.dir_phone.join("2026/May"))
            .unwrap()
            .count(),
        0
    );

    let into = |paths_: &[&str], dir: &str| p.pc.move_items(&p.folder, &paths(paths_), dir);
    assert!(why(into(&["a.txt"], "")).contains("Already in this folder"));
    assert!(why(into(&["2026"], "2026/May")).contains("into itself"));
    let moved = into(&["a.txt", "dir"], "2026/May").unwrap();
    assert_eq!(moved.moved, ["2026/May/a.txt", "2026/May/dir"]);
    assert_eq!(moved.refused, []);
    assert_eq!(names(&p.pc, &p.folder, ""), [("2026".into(), false)]);
    wait_until("the files on the phone", || {
        read(&p.dir_phone.join("2026/May/a.txt")).as_deref() == Some(b"photo")
            && read(&p.dir_phone.join("2026/May/dir/b.txt")).is_some()
            && !p.dir_phone.join("a.txt").exists()
    });

    // An empty folder can go, too, and one made outside the app arrives.
    std::fs::create_dir(p.dir_pc.join("spare")).unwrap();
    wait_until("a folder made in Explorer on the phone", || {
        p.dir_phone.join("spare").is_dir()
    });
    let n = p.phone.delete_files(&p.folder, &paths(&["spare"])).unwrap();
    assert_eq!(n, 0, "no file was deleted");
    assert!(!p.dir_phone.join("spare").exists());
    wait_until("the delete on the pc", || !p.dir_pc.join("spare").exists());
    assert_eq!(names(&p.pc, &p.folder, ""), [("2026".into(), false)]);
}

#[test]
fn a_file_that_is_not_here_is_not_renamed() {
    let p = with_files();
    let r = p.phone.remove_here(&p.folder, &paths(&["a.txt"])).unwrap();
    assert_eq!(r.files, 1);
    let e = why(p.phone.rename_item(&p.folder, "a.txt", "b.txt"));
    assert!(e.contains("Download it first"), "{e}");
    std::thread::sleep(QUIET);
    assert_eq!(read(&p.dir_pc.join("a.txt")).unwrap(), b"photo");
}

/// Windows refuses to move a file that another program holds open.
#[cfg(windows)]
#[test]
fn a_file_in_use_stays_and_the_rest_moves() {
    use std::os::windows::fs::OpenOptionsExt;
    let p = with_files();
    let held = File::options()
        .read(true)
        .share_mode(1) // FILE_SHARE_READ: no rename, no delete
        .open(p.dir_pc.join("a.txt"))
        .unwrap();
    let e = why(p.pc.rename_item(&p.folder, "a.txt", "b.txt"));
    assert!(e.contains("open in another program"), "{e}");
    p.pc.make_dir(&p.folder, "", "new").unwrap();
    let r =
        p.pc.move_items(&p.folder, &paths(&["a.txt", "dir"]), "new")
            .unwrap();
    assert_eq!((r.moved.len(), r.refused.len()), (1, 1), "{r:?}");
    drop(held);
    wait_until("the folder on the phone", || {
        read(&p.dir_phone.join("new/dir/b.txt")).is_some() && !p.dir_phone.join("dir").exists()
    });
    assert_eq!(read(&p.dir_pc.join("a.txt")).unwrap(), b"photo");
    assert_eq!(read(&p.dir_phone.join("a.txt")).unwrap(), b"photo");
}
