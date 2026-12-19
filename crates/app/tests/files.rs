//! The files list on a real folder: pages, subdirectories first, and the
//! same answers with the daemon running and stopped (D24).

use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, FileItem, StdOpener};

fn names(items: &[FileItem]) -> Vec<&str> {
    items.iter().map(|i| i.name.as_str()).collect()
}

/// Every item of `dir`, fetched `n` at a time.
fn whole(app: &App, folder: &str, dir: &str, n: usize) -> Vec<FileItem> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = app.list_files(folder, dir, cursor.as_deref(), n).unwrap();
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

    // Daemon stopped: the app opens the engine itself.
    assert!(app.stop().unwrap());
    let reports = whole(&app, &folder, "Reports", 1);
    assert_eq!(names(&reports), ["2026", "plan.docx"]);
    assert_eq!(reports[0].path, "Reports/2026");
    let deep = whole(&app, &folder, "Reports/2026/", 10);
    assert_eq!(deep[0].path, "Reports/2026/budget.xlsx");
    assert_eq!(deep[0].size, 300);
    assert!(whole(&app, &folder, "Nowhere", 10).is_empty());

    // A page that ends with the last directory points at the first file.
    let p = app.list_files(&folder, "", None, 2).unwrap();
    assert_eq!(names(&p.items), ["Photos", "Reports"]);
    let p = app.list_files(&folder, "", p.next.as_deref(), 2).unwrap();
    assert_eq!(names(&p.items), ["a.txt", "notes.txt"]);
    assert_eq!(p.next, None);

    for bad in ["../x", "a//b", "./a"] {
        let e = app.list_files(&folder, bad, None, 10).unwrap_err();
        assert!(e.to_string().contains("folder-relative"), "{e}");
    }
    let e = app.list_files(&folder, "", Some("zz"), 10).unwrap_err();
    assert!(e.to_string().contains("position"), "{e}");
    let e = app.list_files("no-such-folder", "", None, 10).unwrap_err();
    assert!(e.to_string().contains("no-such-folder"), "{e}");
}
