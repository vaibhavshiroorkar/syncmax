//! Add files to a folder from the app (D34): copies that never replace a
//! file, names every device can store, and refusals that write nothing.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use syncmax_app::{App, Direction, FileQuery, Source, StdOpener};

struct Setup {
    _tmp: tempfile::TempDir,
    app: App,
    folder: String,
    dir: PathBuf,
    src: PathBuf,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("docs");
    std::fs::create_dir_all(dir.join("Photos")).unwrap();
    std::fs::write(dir.join("Photos/beach.jpg"), "old beach").unwrap();
    let src = tmp.path().join("picked");
    std::fs::create_dir_all(&src).unwrap();
    let app = App::open(tmp.path().join("home"), Arc::new(StdOpener)).unwrap();
    app.set_up("pc", Some("127.0.0.1:0".parse().unwrap()))
        .unwrap();
    let folder = app.add_folder(dir.to_str().unwrap(), None).unwrap().id;
    Setup {
        _tmp: tmp,
        app,
        folder,
        dir,
        src,
    }
}

/// A picked file named `name` holding `body`.
fn source(dir: &Path, name: &str, body: &str) -> Source {
    // Each source its own file: one open handle per path.
    static N: AtomicUsize = AtomicUsize::new(0);
    let path = dir.join(format!("src-{}", N.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&path, body).unwrap();
    Source {
        name: name.to_string(),
        file: File::open(path).unwrap(),
    }
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn temps_left(dir: &Path) -> usize {
    match std::fs::read_dir(dir.join(".syncmax/tmp")) {
        Ok(rd) => rd.count(),
        Err(_) => 0,
    }
}

#[test]
fn files_are_copied_in_and_listed_at_once() {
    let s = setup();
    let added = s
        .app
        .add_files(
            &s.folder,
            "Photos",
            vec![
                source(&s.src, "sunset.jpg", "sunset"),
                source(&s.src, "notes.txt", "a note"),
            ],
        )
        .unwrap();
    let paths: Vec<&str> = added.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(paths, ["Photos/sunset.jpg", "Photos/notes.txt"]);
    assert!(added.iter().all(|a| !a.ignored));
    assert_eq!(read(s.dir.join("Photos/sunset.jpg")), "sunset");
    assert_eq!(read(s.dir.join("Photos/notes.txt")), "a note");
    assert_eq!(temps_left(&s.dir), 0);

    // The scan ran: the files list shows them without waiting.
    let page = s
        .app
        .list_files(&s.folder, "Photos", &FileQuery::default(), None, 100)
        .unwrap();
    let names: Vec<&str> = page.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["beach.jpg", "notes.txt", "sunset.jpg"]);
}

#[test]
fn a_taken_name_gets_a_number_and_the_old_file_stays() {
    let s = setup();
    let added = s
        .app
        .add_files(
            &s.folder,
            "Photos",
            vec![
                source(&s.src, "beach.jpg", "new beach"),
                source(&s.src, "beach.jpg", "newer beach"),
            ],
        )
        .unwrap();
    let paths: Vec<&str> = added.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(paths, ["Photos/beach (2).jpg", "Photos/beach (3).jpg"]);
    assert_eq!(read(s.dir.join("Photos/beach.jpg")), "old beach");
    assert_eq!(read(s.dir.join("Photos/beach (2).jpg")), "new beach");
    assert_eq!(read(s.dir.join("Photos/beach (3).jpg")), "newer beach");

    // A name with no extension, and one that starts with a dot.
    std::fs::write(s.dir.join("README"), "r").unwrap();
    std::fs::write(s.dir.join(".env"), "e").unwrap();
    let added = s
        .app
        .add_files(
            &s.folder,
            "",
            vec![source(&s.src, "README", "r2"), source(&s.src, ".env", "e2")],
        )
        .unwrap();
    let paths: Vec<&str> = added.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(paths, ["README (2)", ".env (2)"]);
}

#[test]
fn names_windows_cannot_store_are_fixed_or_refused() {
    let s = setup();
    let added = s
        .app
        .add_files(
            &s.folder,
            "",
            vec![
                source(&s.src, "re:port?.txt", "1"),
                source(&s.src, "a/b\\c.txt", "2"),
                source(&s.src, "trailing. ", "3"),
            ],
        )
        .unwrap();
    let paths: Vec<&str> = added.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(paths, ["re_port_.txt", "a_b_c.txt", "trailing"]);

    let err = s
        .app
        .add_files(&s.folder, "", vec![source(&s.src, "CON.txt", "4")])
        .unwrap_err()
        .to_string();
    assert!(err.contains("CON.txt"), "{err}");
    assert!(!s.dir.join("CON.txt").exists());
    let err = s
        .app
        .add_files(&s.folder, "", vec![source(&s.src, ".syncmax", "5")])
        .unwrap_err()
        .to_string();
    assert!(err.contains(".syncmax"), "{err}");
    assert_eq!(temps_left(&s.dir), 0);
}

#[test]
fn a_receive_only_folder_refuses_and_writes_nothing() {
    let s = setup();
    s.app
        .set_direction(
            &s.folder,
            Direction::ReceiveOnly {
                keep_deleted: false,
            },
        )
        .unwrap();
    let err = s
        .app
        .add_files(&s.folder, "", vec![source(&s.src, "x.txt", "x")])
        .unwrap_err()
        .to_string();
    assert!(err.contains("Receive only"), "{err}");
    assert!(!s.dir.join("x.txt").exists());
    assert_eq!(temps_left(&s.dir), 0);
}

#[test]
fn a_missing_folder_refuses_and_writes_nothing() {
    let s = setup();
    std::fs::remove_dir_all(&s.dir).unwrap();
    let err = s
        .app
        .add_files(&s.folder, "", vec![source(&s.src, "x.txt", "x")])
        .unwrap_err()
        .to_string();
    assert!(err.contains("missing"), "{err}");
    assert!(!s.dir.exists(), "the folder was made again");
}

#[test]
fn an_ignored_name_is_added_and_reported() {
    let s = setup();
    let added = s
        .app
        .add_files(&s.folder, "", vec![source(&s.src, ".DS_Store", "x")])
        .unwrap();
    assert_eq!(added.len(), 1);
    assert!(added[0].ignored);
    assert!(s.dir.join(".DS_Store").exists());
}

#[test]
fn a_path_outside_the_folder_is_refused() {
    let s = setup();
    for dir in ["..", "Photos/../..", ".syncmax"] {
        let r = s
            .app
            .add_files(&s.folder, dir, vec![source(&s.src, "x.txt", "x")]);
        assert!(r.is_err(), "{dir} was accepted");
    }
}

#[test]
fn a_dropped_folder_keeps_its_shape_and_replaces_nothing() {
    let s = setup();
    let photos = s.src.join("Photos");
    std::fs::create_dir_all(photos.join("2026/May")).unwrap();
    std::fs::create_dir_all(photos.join("empty")).unwrap();
    std::fs::write(photos.join("beach.jpg"), "new beach").unwrap();
    std::fs::write(photos.join("2026/May/a.jpg"), "a").unwrap();
    // It was a synced folder itself: its own files stay out.
    std::fs::create_dir_all(photos.join(".syncmax")).unwrap();
    std::fs::write(photos.join(".syncmax/folder-id"), "other").unwrap();
    let note = s.src.join("note.txt");
    std::fs::write(&note, "n").unwrap();

    let added = s
        .app
        .add_paths(&s.folder, "", &[photos.clone(), note.clone()])
        .unwrap();
    let paths: Vec<&str> = added.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(
        paths,
        ["Photos/2026/May/a.jpg", "Photos/beach (2).jpg", "note.txt"]
    );
    assert_eq!(read(s.dir.join("Photos/beach.jpg")), "old beach");
    assert_eq!(read(s.dir.join("Photos/beach (2).jpg")), "new beach");
    assert_eq!(read(s.dir.join("Photos/2026/May/a.jpg")), "a");
    // Copied, not moved.
    assert!(photos.join("beach.jpg").exists() && note.exists());
    assert_eq!(temps_left(&s.dir), 0);
}

#[test]
fn a_drop_that_cannot_work_writes_nothing() {
    let s = setup();
    let before = std::fs::read_dir(&s.dir).unwrap().count();
    let note = s.src.join("note.txt");
    std::fs::write(&note, "n").unwrap();
    let above = s.dir.parent().unwrap().to_path_buf();
    for (bad, why) in [
        (s.dir.clone(), "holds this synced folder"),
        (above, "holds this synced folder"),
        (s.src.join("gone.txt"), "gone.txt"),
    ] {
        let err = s
            .app
            .add_paths(&s.folder, "", &[note.clone(), bad])
            .unwrap_err()
            .to_string();
        assert!(err.contains(why), "{err}");
    }
    assert_eq!(std::fs::read_dir(&s.dir).unwrap().count(), before);
}
