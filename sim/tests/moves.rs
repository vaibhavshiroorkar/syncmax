//! Rename and move from the app, and new folders (D52). To the other
//! devices a move is a new file and a delete, so a move that would send
//! only the delete must be refused before anything changes.

use std::collections::BTreeMap;

use syncmax_engine::{Direction, IgnoreSettings};
use syncmax_sim::check;
use syncmax_sim::world::World;

const SECOND: i64 = 1_000_000_000;

fn world(devices: usize) -> World {
    let mut w = World::new(1, devices);
    for d in &mut w.devices {
        d.skew = 0;
    }
    w.advance(0);
    w
}

fn settle(w: &mut World) {
    w.advance(SECOND);
    assert!(w.settle(false), "world did not settle");
}

/// `devices` devices that all have `files`.
fn shared(devices: usize, files: &[(&str, &[u8])]) -> World {
    let mut w = world(devices);
    for (p, b) in files {
        w.write(0, p, b);
    }
    settle(&mut w);
    w
}

const TRIP: [(&str, &[u8]); 4] = [
    ("trip/a.jpg", b"a"),
    ("trip/b.jpg", b"b"),
    ("trip/sub/c.jpg", b"c"),
    ("notes.txt", b"notes"),
];

fn files(w: &World, d: usize) -> BTreeMap<String, Vec<u8>> {
    w.devices[d].fs.user_files()
}

fn names(w: &World, d: usize) -> Vec<String> {
    files(w, d).into_keys().collect()
}

fn paths(p: &[&str]) -> Vec<String> {
    p.iter().map(|p| p.to_string()).collect()
}

fn go(w: &mut World, d: usize, items: &[(&str, &str)]) -> Option<bool> {
    let items: Vec<_> = items
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    w.move_items(d, &items)
}

/// Refused, with nothing changed on the disk or in the index.
fn refused(w: &mut World, d: usize, items: &[(&str, &str)]) {
    let before = w.devices[d].fs.all_files();
    let state = w.engine(d).status().unwrap().state_hash;
    assert_eq!(go(w, d, items), Some(false), "{items:?} was not refused");
    assert_eq!(w.devices[d].fs.all_files(), before, "{items:?}");
    assert_eq!(w.engine(d).status().unwrap().state_hash, state);
}

/// The folders in `dir` without a file in them, as the app lists them.
fn empty_dirs(w: &World, dir: &str) -> Vec<String> {
    let ix = w.engine(0).index();
    let mut all = ix.list_dirs(dir, None, usize::MAX).unwrap();
    let path = |d: &str| format!("{dir}/{d}").trim_start_matches('/').to_string();
    all.retain(|d| !ix.any_file_in(&path(d), true).unwrap());
    all
}

fn all_clean(w: &World) {
    assert_eq!(check::all(w), Vec::<String>::new());
}

#[test]
fn a_renamed_file_is_renamed_everywhere_without_sending_it_again() {
    let mut w = shared(3, &TRIP);
    let sent = w.stats.chunk_bytes;
    assert_eq!(go(&mut w, 1, &[("notes.txt", "ideas.txt")]), Some(true));
    // At once, without a scan.
    assert_eq!(files(&w, 1)["ideas.txt"], b"notes");
    settle(&mut w);
    for d in 0..3 {
        assert!(!names(&w, d).contains(&"notes.txt".into()), "d{d}");
        assert_eq!(files(&w, d)["ideas.txt"], b"notes", "d{d}");
    }
    assert_eq!(w.stats.chunk_bytes, sent, "a rename sends no file data");
    all_clean(&w);
}

#[test]
fn a_folder_moves_with_everything_in_it() {
    let mut w = shared(2, &TRIP);
    w.devices[0].fs.user_make_dir("trip/empty");
    settle(&mut w);
    let sent = w.stats.chunk_bytes;
    assert_eq!(
        go(&mut w, 0, &[("trip", "2026/Goa")]),
        Some(false),
        "no 2026"
    );
    assert_eq!(w.make_dir(0, "2026"), Some(true));
    assert_eq!(go(&mut w, 0, &[("trip", "2026/Goa")]), Some(true));
    assert_eq!(w.devices[0].fs.empty_dirs(), ["2026/Goa/empty"]);
    assert_eq!(empty_dirs(&w, "2026/Goa"), ["empty"]);
    settle(&mut w);
    let want = [
        "2026/Goa/a.jpg",
        "2026/Goa/b.jpg",
        "2026/Goa/sub/c.jpg",
        "notes.txt",
    ];
    assert_eq!((names(&w, 0), names(&w, 1)), (paths(&want), paths(&want)));
    assert_eq!(w.stats.chunk_bytes, sent);
    all_clean(&w);

    // And back, over the tombstones of the first move.
    assert_eq!(go(&mut w, 1, &[("2026/Goa", "trip")]), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 0).len(), 4);
    assert_eq!(files(&w, 0)["trip/a.jpg"], b"a");
    all_clean(&w);
}

#[test]
fn several_items_move_together_or_not_at_all() {
    let mut w = shared(2, &[&TRIP[..], &[("old/b.jpg", b"other")]].concat());
    // One name cannot be used, so the other stays too.
    refused(
        &mut w,
        0,
        &[("trip/a.jpg", "old/a.jpg"), ("trip/b.jpg", "old/CON")],
    );
    let two = [("trip/a.jpg", "old/a.jpg"), ("trip/sub", "old/sub")];
    assert_eq!(go(&mut w, 0, &two), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 1)["old/a.jpg"], b"a");
    assert_eq!(files(&w, 1)["old/sub/c.jpg"], b"c");
    assert_eq!(files(&w, 1)["old/b.jpg"], b"other");
    all_clean(&w);
    // An item inside a picked folder goes with the folder.
    let nested = [("old", "new"), ("old/a.jpg", "a.jpg")];
    assert_eq!(go(&mut w, 0, &nested), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 1)["new/a.jpg"], b"a");
    all_clean(&w);
}

#[test]
fn an_impossible_name_is_refused() {
    let mut w = shared(2, &[&TRIP[..], &[("Old/x", b"x")]].concat());
    for (from, to) in [
        // The same name in other letters: two names for one file on most
        // disks.
        ("notes.txt", "Notes.txt"),
        ("notes.txt", "notes.txt"),
        ("trip", "trip/sub/trip"),
        ("notes.txt", "notes.txt/a"),
        ("notes.txt", "nowhere/notes.txt"),
        ("notes.txt", "CON"),
        ("notes.txt", "a:b"),
        ("notes.txt", "a."),
        ("notes.txt", "../notes.txt"),
        ("notes.txt", ".syncmax/notes.txt"),
        ("notes.txt", ""),
        ("gone.txt", "b.txt"),
    ] {
        refused(&mut w, 0, &[(from, to)]);
    }
    // Every file in a folder gets a longer name with it.
    refused(&mut w, 0, &[("trip", &"n".repeat(236))]);
    settle(&mut w);
    all_clean(&w);
}

/// A taken name gets a number (D58), and nothing is replaced.
#[test]
fn a_taken_name_gets_a_number() {
    let mut w = shared(
        2,
        &[
            ("a.txt", b"a"),
            ("b.txt", b"b"),
            ("v1.2/x", b"x"),
            ("to/b.txt", b"old"),
            ("to/V1.2/y", b"y"),
        ],
    );
    // Two at once, and the second finds the name the first one got taken.
    let both = [("a.txt", "to/b.txt"), ("b.txt", "to/B.TXT")];
    assert_eq!(go(&mut w, 0, &both), Some(true));
    // A folder's name has no extension.
    assert_eq!(go(&mut w, 0, &[("v1.2", "to/v1.2")]), Some(true));
    // On the disk, but not scanned yet.
    w.write(0, "fresh.txt", b"fresh");
    w.write(0, "c.txt", b"c");
    w.scan(0);
    w.write(0, "d.txt", b"d");
    assert_eq!(go(&mut w, 0, &[("c.txt", "d.txt")]), Some(true));
    settle(&mut w);
    for d in 0..2 {
        let f = files(&w, d);
        let all: Vec<_> = f.iter().map(|(p, b)| (p.as_str(), &b[..])).collect();
        let want: [(&str, &[u8]); 8] = [
            ("d (2).txt", b"c"),
            ("d.txt", b"d"),
            ("fresh.txt", b"fresh"),
            ("to/B (3).TXT", b"b"),
            ("to/V1.2/y", b"y"),
            ("to/b (2).txt", b"a"),
            ("to/b.txt", b"old"),
            ("to/v1.2 (2)/x", b"x"),
        ];
        assert_eq!(all, want, "device {d}");
    }
    all_clean(&w);
    // The free name would be the one it has already.
    refused(&mut w, 0, &[("d (2).txt", "d.txt")]);
}

/// The other devices would get the delete and never the file.
#[test]
fn a_file_that_is_not_here_cannot_move() {
    let mut w = shared(2, &TRIP);
    assert_eq!(w.start_removal(1, &paths(&["trip/a.jpg"])), Some(true));
    settle(&mut w);
    assert_eq!(w.away(1), ["trip/a.jpg"]);
    refused(&mut w, 1, &[("trip/a.jpg", "a.jpg")]);
    refused(&mut w, 1, &[("trip", "goa")]);
    // Its name is taken all the same.
    assert_eq!(go(&mut w, 1, &[("notes.txt", "trip/a.jpg")]), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 0)["trip/a.jpg"], b"a");
    assert_eq!(files(&w, 0)["trip/a (2).jpg"], b"notes");
    // The device that has it all can, and the other follows.
    assert_eq!(go(&mut w, 0, &[("trip", "goa")]), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 0)["goa/a.jpg"], b"a");
    assert!(check::never_destroy(&w).is_empty());
    assert!(check::someone_has_it(&w).is_empty());
}

#[test]
fn a_move_into_an_ignored_name_is_refused() {
    let mut w = shared(2, &TRIP);
    let ignore = IgnoreSettings {
        patterns: vec!["*.tmp".into(), "private/".into(), "*.png".into()],
        defaults: false,
    };
    assert_eq!(w.set_ignores(0, ignore), Some(true));
    refused(&mut w, 0, &[("notes.txt", "notes.tmp")]);
    refused(&mut w, 0, &[("trip", "private")]);
    assert_eq!(w.make_dir(0, "private"), Some(false));
    // An ignored file that never synced goes along with its folder.
    w.write(0, "trip/x.png", b"mine");
    assert_eq!(go(&mut w, 0, &[("trip", "goa")]), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 0)["goa/x.png"], b"mine");
    assert_eq!(names(&w, 1).len(), 4);
    assert!(check::never_destroy(&w).is_empty());
}

#[test]
fn a_synced_file_that_is_ignored_now_holds_its_folder() {
    let mut w = shared(2, &TRIP);
    let ignore = IgnoreSettings {
        patterns: vec!["c.jpg".into()],
        defaults: false,
    };
    assert_eq!(w.set_ignores(0, ignore), Some(true));
    refused(&mut w, 0, &[("trip", "goa")]);
    assert_eq!(go(&mut w, 0, &[("trip/a.jpg", "a.jpg")]), Some(true));
    // Also if only the old name is ignored: that path takes no change.
    let ignore = IgnoreSettings {
        patterns: vec!["trip/sub/c.jpg".into()],
        defaults: false,
    };
    assert_eq!(w.set_ignores(0, ignore), Some(true));
    refused(&mut w, 0, &[("trip", "goa")]);
}

#[test]
fn a_receive_only_folder_moves_nothing() {
    let mut w = shared(2, &TRIP);
    let mode = Direction::ReceiveOnly { keep_deleted: true };
    w.app_call(1, |e, t| e.set_direction(mode, t));
    refused(&mut w, 1, &[("notes.txt", "ideas.txt")]);
    assert_eq!(w.make_dir(1, "new"), Some(false));
    w.app_call(1, |e, t| e.set_direction(Direction::SendOnly, t));
    assert_eq!(go(&mut w, 1, &[("notes.txt", "ideas.txt")]), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 0)["ideas.txt"], b"notes");
}

#[test]
fn a_file_changed_since_the_scan_is_not_moved_under_its_old_version() {
    let mut w = shared(2, &TRIP);
    w.advance(SECOND);
    w.write(0, "trip/b.jpg", b"edited just now");
    refused(&mut w, 0, &[("trip", "goa")]);
    assert!(w.engine(0).wants_scan());
    w.scan(0);
    // A file no scan saw yet goes along, and the next scan finds it.
    w.write(0, "trip/new.jpg", b"new");
    assert_eq!(go(&mut w, 0, &[("trip", "goa")]), Some(true));
    assert!(w.engine(0).wants_scan());
    settle(&mut w);
    assert_eq!(files(&w, 1)["goa/b.jpg"], b"edited just now");
    assert_eq!(files(&w, 1)["goa/new.jpg"], b"new");
    all_clean(&w);
}

#[test]
fn an_edit_made_elsewhere_meanwhile_is_kept() {
    let mut w = shared(2, &TRIP);
    w.set_link(0, 1, false);
    w.advance(SECOND);
    w.write(1, "trip/a.jpg", b"edited on the other device");
    w.scan(1);
    assert_eq!(go(&mut w, 0, &[("trip", "goa")]), Some(true));
    settle(&mut w);
    // Edit beats delete (rule 3): both are there, everywhere.
    for d in 0..2 {
        assert_eq!(files(&w, d)["goa/a.jpg"], b"a");
        assert_eq!(files(&w, d)["trip/a.jpg"], b"edited on the other device");
    }
    all_clean(&w);
}

#[test]
fn a_change_on_its_way_holds_the_folder() {
    let mut w = shared(2, &TRIP);
    // The guard keeps these waiting on the second device.
    for i in 0..60 {
        w.write(0, &format!("many/{i}"), b"1");
    }
    settle(&mut w);
    w.advance(SECOND);
    for i in 0..60 {
        w.write(0, &format!("many/{i}"), b"2");
    }
    w.settle(false);
    assert!(w.engine(1).status().unwrap().guard_waiting.is_some());
    refused(&mut w, 1, &[("many", "few")]);
    assert_eq!(go(&mut w, 1, &[("notes.txt", "ideas.txt")]), Some(true));
    assert!(w.settle(true));
    all_clean(&w);
}

#[test]
fn empty_folders_are_made_listed_moved_and_deleted() {
    let mut w = shared(2, &TRIP);
    assert_eq!(w.make_dir(0, "new"), Some(true));
    assert_eq!(w.make_dir(0, "new/inner"), Some(true));
    for wrong in ["a/b", "CON", ""] {
        assert_eq!(w.make_dir(0, wrong), Some(false), "{wrong}");
    }
    let empty = empty_dirs;
    assert_eq!(
        (empty(&w, ""), empty(&w, "new")),
        (paths(&["new"]), paths(&["inner"]))
    );
    for (taken, made) in [
        ("NEW", "NEW (2)"),
        ("trip", "trip (2)"),
        ("notes.txt", "notes.txt (2)"),
    ] {
        assert_eq!(w.make_dir(0, taken), Some(true), "{taken}");
        assert!(w.devices[0].fs.user_dirs().contains(made), "{made}");
        w.devices[0].fs.user_remove_dir(made);
    }
    // Still known after a restart, and one made in Explorer too.
    w.devices[0].fs.user_make_dir("byhand");
    w.restart(0);
    settle(&mut w);
    assert_eq!(empty(&w, ""), ["byhand", "new"]);
    assert_eq!(go(&mut w, 0, &[("byhand", "new/byhand")]), Some(true));
    assert_eq!(empty(&w, "new"), ["byhand", "inner"]);
    // One with a file in it is an ordinary folder.
    w.write(0, "new/inner/x", b"x");
    settle(&mut w);
    assert_eq!(
        (empty(&w, ""), empty(&w, "new")),
        (paths(&[]), paths(&["byhand"]))
    );
    assert_eq!(files(&w, 1)["new/inner/x"], b"x");
    // Deleting a folder leaves no empty ones behind.
    assert_eq!(
        w.app_call(0, |e, t| e.delete(&paths(&["new"]), t)),
        Some(true)
    );
    assert_eq!(w.devices[0].fs.empty_dirs(), Vec::<String>::new());
    assert_eq!(empty(&w, ""), Vec::<String>::new());
    assert_eq!(w.make_dir(0, "solo"), Some(true));
    assert_eq!(
        w.app_call(0, |e, t| e.delete(&paths(&["solo"]), t)),
        Some(true)
    );
    assert_eq!(w.devices[0].fs.empty_dirs(), Vec::<String>::new());
    settle(&mut w);
    all_clean(&w);
}

/// A crash at each step of a move, as an error and as a killed program.
#[test]
fn a_crash_during_a_move_loses_nothing() {
    let mut moved = 0;
    for kill in [false, true] {
        for after in 1..40 {
            let mut w = shared(2, &TRIP);
            let fs = w.devices[0].fs.clone();
            if kill {
                fs.arm_kill(after);
            } else {
                fs.arm_crash(after);
            }
            let items = [("trip", "goa"), ("notes.txt", "ideas.txt")];
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                go(&mut w, 0, &items);
            }));
            if run.is_err() {
                w.restart(0);
            }
            fs.disarm_crash();
            settle(&mut w);
            let what = format!("kill {kill}, after {after}");
            assert_eq!(check::all(&w), Vec::<String>::new(), "{what}");
            moved += usize::from(files(&w, 1).contains_key("goa/a.jpg"));
            let mut held: Vec<Vec<u8>> = files(&w, 1).into_values().collect();
            held.sort();
            assert_eq!(held, [&b"a"[..], b"b", b"c", b"notes"], "{what}");
        }
    }
    // Some runs crash before the move, and some after it or not at all.
    assert!((20..78).contains(&moved), "{moved} of 78 moved");
}

#[test]
fn random_moves_keep_the_invariants() {
    let p = syncmax_sim::Params {
        move_ops: true,
        remove_ops: true,
        app_ops: true,
        ..Default::default()
    };
    let mut done = 0;
    for seed in 0..15 {
        let r = syncmax_sim::run_seed(seed, &p);
        assert!(r.problems.is_empty(), "seed {seed}: {:#?}", r.problems);
        done += r.stats.app_done;
    }
    assert!(done > 100, "only {done} actions ran");
}
