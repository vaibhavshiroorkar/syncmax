//! The files list on a real folder: pages, subdirectories first, and the
//! same answers with the daemon running and stopped (D24).

use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, DirItem, FileItem, FileQuery, FileSort, StdOpener};

fn names(items: &[FileItem]) -> Vec<&str> {
    items.iter().map(|i| i.name.as_str()).collect()
}

/// Every item of `dir`, fetched `n` at a time.
fn whole(app: &App, folder: &str, dir: &str, n: usize) -> Vec<FileItem> {
    every(app, folder, dir, &FileQuery::default(), n)
}

fn every(app: &App, folder: &str, dir: &str, q: &FileQuery, n: usize) -> Vec<FileItem> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = app
            .list_files(folder, dir, q, cursor.as_deref(), n)
            .unwrap();
        assert!(page.items.len() <= n);
        out.extend(page.items);
        match page.next {
            Some(next) => cursor = Some(next),
            None => return out,
        }
    }
}

#[test]
fn a_folder_lists_its_directories_then_files_in_pages() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("docs");
    for (p, body) in [
        ("notes.txt", "n".repeat(10)),
        ("a.txt", "a".into()),
        ("Reports/2026/budget.xlsx", "b".repeat(300)),
        ("Reports/plan.docx", "p".into()),
        ("Photos/beach.jpg", "j".into()),
    ] {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    let app = App::open(tmp.path().join("home"), Arc::new(StdOpener)).unwrap();
    app.set_up("pc", Some("127.0.0.1:0".parse().unwrap()))
        .unwrap();
    let folder = app.add_folder(dir.to_str().unwrap(), None).unwrap().id;

    // Daemon running: the call goes to the folder thread. The first scan
    // fills the index.
    app.start().unwrap();
    let start = Instant::now();
    while whole(&app, &folder, "", 100).len() < 4 {
        assert!(start.elapsed() < Duration::from_secs(30), "no first scan");
        std::thread::sleep(Duration::from_millis(100));
    }
    let top = whole(&app, &folder, "", 100);
    assert_eq!(names(&top), ["Photos", "Reports", "a.txt", "notes.txt"]);
    assert!(top[0].is_dir && top[0].made_on.is_none());
    let notes = &top[3];
    assert_eq!(
        (notes.path.as_str(), notes.size, notes.is_dir, notes.local),
        ("notes.txt", 10, false, true)
    );
    assert_eq!(notes.made_on.as_deref(), Some("pc"));
    assert!(notes.made_here && notes.incoming_from.is_none());
    assert!(notes.mtime > 0);

    // Pages of one give the same list, across the directories-then-files
    // seam.
    assert_eq!(whole(&app, &folder, "", 1), top);

    let open = ["", "Reports", "Photos", "Nowhere"].map(String::from);
    let tree = app.list_dirs(&folder, &open).unwrap();

    // Daemon stopped: the app opens the engine itself.
    assert!(app.stop().unwrap());
    assert_eq!(app.list_dirs(&folder, &open).unwrap(), tree);
    let level = |i: usize| {
        let row = |d: &DirItem| (d.path.clone(), d.has_dirs);
        tree[i].iter().map(row).collect::<Vec<_>>()
    };
    assert_eq!(
        level(0),
        [("Photos".into(), false), ("Reports".into(), true)]
    );
    assert_eq!(level(1), [("Reports/2026".into(), false)]);
    assert_eq!(tree[1][0].name, "2026");
    assert!(level(2).is_empty() && level(3).is_empty());
    assert!(app.list_dirs(&folder, &["../x".into()]).is_err());
    let reports = whole(&app, &folder, "Reports", 1);
    assert_eq!(names(&reports), ["2026", "plan.docx"]);
    assert_eq!(reports[0].path, "Reports/2026");
    let deep = whole(&app, &folder, "Reports/2026/", 10);
    assert_eq!(deep[0].path, "Reports/2026/budget.xlsx");
    assert_eq!(deep[0].size, 300);
    assert!(whole(&app, &folder, "Nowhere", 10).is_empty());

    let q = FileQuery::default();
    // A page that ends with the last directory points at the first file.
    let p = app.list_files(&folder, "", &q, None, 2).unwrap();
    assert_eq!(names(&p.items), ["Photos", "Reports"]);
    let p = app
        .list_files(&folder, "", &q, p.next.as_deref(), 2)
        .unwrap();
    assert_eq!(names(&p.items), ["a.txt", "notes.txt"]);
    assert_eq!(p.next, None);

    for bad in ["zz", "f:1", "f:x:a.txt"] {
        let e = app.list_files(&folder, "", &q, Some(bad), 10).unwrap_err();
        assert!(e.to_string().contains("position"), "{e}");
    }
    for bad in ["../x", "a//b", "./a"] {
        let e = app.list_files(&folder, bad, &q, None, 10).unwrap_err();
        assert!(e.to_string().contains("folder-relative"), "{e}");
    }
    let e = app
        .list_files("no-such-folder", "", &q, None, 10)
        .unwrap_err();
    assert!(e.to_string().contains("no-such-folder"), "{e}");
}

/// A folder whose files were written in a known order, scanned once.
fn sorted_folder(tmp: &std::path::Path) -> (App, String) {
    let dir = tmp.join("docs");
    let start = std::time::SystemTime::now() - Duration::from_secs(9000);
    for (i, (p, size)) in [
        ("b.txt", 30),
        ("C.jpg", 10),
        ("a.pdf", 20),
        ("README", 5),
        ("zoo/Beach 2.JPG", 40),
        ("Beach/a", 1),
        ("caf\u{e9}/BEACH \u{c9}T\u{c9}.jpg", 7),
    ]
    .into_iter()
    .enumerate()
    {
        let path = dir.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vec![b'x'; size]).unwrap();
        let f = std::fs::File::options().write(true).open(&path).unwrap();
        f.set_modified(start + Duration::from_secs(i as u64 * 60))
            .unwrap();
    }
    let app = App::open(tmp.join("home"), Arc::new(StdOpener)).unwrap();
    app.set_up("pc", Some("127.0.0.1:0".parse().unwrap()))
        .unwrap();
    let folder = app.add_folder(dir.to_str().unwrap(), None).unwrap().id;
    app.start().unwrap();
    let start = Instant::now();
    while whole(&app, &folder, "", 100).len() < 7 {
        assert!(start.elapsed() < Duration::from_secs(30), "no first scan");
        std::thread::sleep(Duration::from_millis(100));
    }
    app.stop().unwrap();
    (app, folder)
}

#[test]
fn every_order_is_the_same_whole_or_in_pages() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, folder) = sorted_folder(tmp.path());
    let dirs = ["Beach", "caf\u{e9}", "zoo"];
    for (sort, files) in [
        (FileSort::Name, ["a.pdf", "b.txt", "C.jpg", "README"]),
        (FileSort::Newest, ["README", "a.pdf", "C.jpg", "b.txt"]),
        (FileSort::Largest, ["b.txt", "a.pdf", "C.jpg", "README"]),
        (FileSort::Type, ["README", "C.jpg", "a.pdf", "b.txt"]),
    ] {
        let q = FileQuery {
            sort,
            ..FileQuery::default()
        };
        for n in [100, 3, 2, 1] {
            let got = every(&app, &folder, "", &q, n);
            assert_eq!(
                names(&got),
                [&dirs[..], &files[..]].concat(),
                "{sort:?} {n}"
            );
        }
    }
}

#[test]
fn search_finds_words_in_any_case_order_and_depth() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, folder) = sorted_folder(tmp.path());
    let find = |dir: &str, text: &str, sort| {
        let q = FileQuery {
            sort,
            search: text.into(),
        };
        let all = every(&app, &folder, dir, &q, 100);
        assert_eq!(every(&app, &folder, dir, &q, 1), all, "{text}");
        assert!(all.iter().all(|f| !f.is_dir));
        all.into_iter().map(|f| f.path).collect::<Vec<_>>()
    };
    let summer = "caf\u{e9}/BEACH \u{c9}T\u{c9}.jpg";
    // A folder's name counts too: its files are what the user wants.
    assert_eq!(
        find("", "beach", FileSort::Name),
        ["Beach/a", "zoo/Beach 2.JPG", summer]
    );
    assert_eq!(
        find("", " beach  JPG ", FileSort::Largest),
        ["zoo/Beach 2.JPG", summer]
    );
    assert_eq!(find("", "\u{e9}t\u{e9}", FileSort::Name), [summer]);
    // Below a directory, that directory's own name does not count.
    assert_eq!(find("zoo", "zoo", FileSort::Name), [""; 0]);
    assert_eq!(find("zoo", "jpg", FileSort::Name), ["zoo/Beach 2.JPG"]);
    assert_eq!(find("", "100%_", FileSort::Name), [""; 0]);
}

#[test]
fn a_file_is_read_up_to_a_limit_and_only_if_the_folder_has_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, folder) = sorted_folder(tmp.path());
    let all = app.read_file(&folder, "a.pdf", 20).unwrap();
    assert_eq!((all.bytes, all.cut), (vec![b'x'; 20], false));
    let some = app.read_file(&folder, "a.pdf", 19).unwrap();
    assert_eq!((some.bytes, some.cut), (vec![b'x'; 19], true));
    let deep = app
        .read_file(&folder, "caf\u{e9}/BEACH \u{c9}T\u{c9}.jpg", u64::MAX)
        .unwrap();
    assert_eq!((deep.bytes.len(), deep.cut), (7, false));

    std::fs::write(tmp.path().join("outside.txt"), "secret").unwrap();
    std::fs::write(tmp.path().join("docs/.syncmax/own.txt"), "own").unwrap();
    for bad in ["../outside.txt", ".syncmax/own.txt", "nope.txt", "zoo", ""] {
        let e = app.read_file(&folder, bad, 100).unwrap_err();
        assert!(e.to_string().contains("no longer"), "{bad}: {e}");
    }
    // Gone from the disk, not yet from the index.
    std::fs::remove_file(tmp.path().join("docs/a.pdf")).unwrap();
    assert!(app.read_file(&folder, "a.pdf", 20).is_err());
}
