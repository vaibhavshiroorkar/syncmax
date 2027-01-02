//! Empty folders sync (D57). A folder without files is a row in the index
//! of its own, so it arrives, goes and moves as a file does, and no file
//! is ever lost because of one.

use std::collections::BTreeMap;

use syncmax_engine::{Direction, IgnoreSettings};
use syncmax_sim::check;
use syncmax_sim::world::World;
use syncmax_types::dir_mark;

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

fn shared(devices: usize, files: &[(&str, &[u8])], dirs: &[&str]) -> World {
    let mut w = world(devices);
    for (p, b) in files {
        w.write(0, p, b);
    }
    for d in dirs {
        w.devices[0].fs.user_make_dir(d);
    }
    settle(&mut w);
    w
}

fn paths(p: &[&str]) -> Vec<String> {
    p.iter().map(|p| p.to_string()).collect()
}

fn dirs(w: &World, d: usize) -> Vec<String> {
    w.devices[d].fs.user_dirs().into_iter().collect()
}

fn files(w: &World, d: usize) -> BTreeMap<String, Vec<u8>> {
    w.devices[d].fs.user_files()
}

/// Every device has just these folders, and all invariants hold.
fn all_have(w: &World, want: &[&str]) {
    for d in 0..w.devices.len() {
        assert_eq!(dirs(w, d), want, "d{d}");
    }
    assert_eq!(check::all(w), Vec::<String>::new());
}

fn delete(w: &mut World, d: usize, p: &[&str]) -> Option<bool> {
    let p = paths(p);
    w.app_call(d, |e, now| e.delete(&p, now))
}

#[test]
fn an_empty_folder_arrives_everywhere_and_writes_no_file() {
    let mut w = shared(3, &[("a.txt", b"a")], &["byhand", "deep/inner"]);
    assert_eq!(w.make_dir(1, "app"), Some(true));
    assert_eq!(w.make_dir(1, "app/2026"), Some(true));
    settle(&mut w);
    all_have(&w, &["app", "app/2026", "byhand", "deep", "deep/inner"]);
    assert_eq!(files(&w, 2).len(), 1);
    // Nothing more to say once all have them, also after a restart.
    let seq = w.engine(0).index().local_seq().unwrap();
    w.restart(0);
    settle(&mut w);
    assert_eq!(w.engine(0).index().local_seq().unwrap(), seq);
}

#[test]
fn a_folder_deleted_on_one_device_goes_everywhere() {
    let mut w = shared(3, &[], &["one", "two/in", "three/in", "four"]);
    // In a file manager, and in the app.
    w.devices[1].fs.user_remove_dir("one");
    w.devices[2].fs.user_remove_dir("two");
    assert_eq!(delete(&mut w, 0, &["three"]), Some(true));
    assert_eq!(dirs(&w, 0), ["four", "one", "two", "two/in"]);
    settle(&mut w);
    all_have(&w, &["four"]);
    // And the same name can come back.
    assert_eq!(w.make_dir(2, "one"), Some(true));
    settle(&mut w);
    all_have(&w, &["four", "one"]);
    for d in 0..3 {
        assert!(w.engine(d).history(None).unwrap().is_empty(), "d{d}");
    }
}

#[test]
fn a_file_added_to_a_folder_deleted_elsewhere_stays_everywhere() {
    for app in [false, true] {
        let mut w = shared(2, &[], &["trip"]);
        w.set_link(0, 1, false);
        if app {
            assert_eq!(delete(&mut w, 0, &["trip"]), Some(true));
        } else {
            w.devices[0].fs.user_remove_dir("trip");
            w.scan(0);
        }
        w.write(1, "trip/a.jpg", b"a");
        // Whether or not the delete arrives before a scan saw the file.
        settle(&mut w);
        all_have(&w, &["trip"]);
        assert_eq!(files(&w, 0)["trip/a.jpg"], b"a");
    }
}

/// The folder was made for its own sake: its last file leaves it there.
#[test]
fn a_made_folder_outlasts_its_files() {
    let mut w = shared(2, &[], &["trip"]);
    for app in [false, true] {
        w.write(0, "trip/a.jpg", b"a");
        settle(&mut w);
        assert_eq!(files(&w, 1).len(), 1);
        if app {
            assert_eq!(delete(&mut w, 0, &["trip/a.jpg"]), Some(true));
        } else {
            w.devices[0].fs.user_delete_in_place("trip/a.jpg");
        }
        settle(&mut w);
        all_have(&w, &["trip"]);
        assert!(files(&w, 1).is_empty());
    }
    // The same when its last file moves out.
    w.write(0, "trip/b.jpg", b"b");
    settle(&mut w);
    let out = [("trip/b.jpg".to_string(), "b.jpg".to_string())];
    assert_eq!(w.move_items(1, &out), Some(true));
    settle(&mut w);
    all_have(&w, &["trip"]);
}

/// Emptied in a file manager, a folder is still there, so it is elsewhere.
#[test]
fn a_folder_emptied_by_hand_stays_everywhere() {
    let mut w = shared(3, &[("trip/a.jpg", b"a")], &[]);
    w.devices[0].fs.user_delete_in_place("trip/a.jpg");
    settle(&mut w);
    all_have(&w, &["trip"]);
    // Deleted with its files, it goes as a whole.
    w.write(1, "trip/b.jpg", b"b");
    w.write(1, "trip/in/c.jpg", b"c");
    settle(&mut w);
    w.devices[1].fs.user_remove_dir("trip");
    settle(&mut w);
    all_have(&w, &[]);
}

#[test]
fn a_renamed_folder_is_renamed_everywhere() {
    let mut w = shared(2, &[("x/f", b"f")], &["empty", "x/in"]);
    let go = |w: &mut World, a: &str, b: &str| {
        let r = w.move_items(1, &[(a.to_string(), b.to_string())]);
        assert_eq!(r, Some(true), "{a} to {b}");
        settle(w);
    };
    go(&mut w, "empty", "full");
    all_have(&w, &["full", "x", "x/in"]);
    go(&mut w, "x", "full/x");
    all_have(&w, &["full", "full/x", "full/x/in"]);
    // Out again: the folder it was in was made for its own sake.
    go(&mut w, "full/x", "x");
    all_have(&w, &["full", "x", "x/in"]);
}

#[test]
fn removed_from_one_device_it_stays_on_the_others() {
    let mut w = shared(2, &[("trip/f", b"f")], &["trip/in/deep"]);
    w.write(0, "trip/in/g", b"g");
    settle(&mut w);
    let all = ["trip", "trip/in", "trip/in/deep"];
    assert_eq!(w.start_removal(1, &paths(&["trip"])), Some(true));
    settle(&mut w);
    let r = w.engine(1).removal().unwrap();
    // The user removed two files, whatever stands for the folders.
    assert_eq!(r.removed, ["trip/f", "trip/in/g"]);
    assert_eq!((r.waiting, r.refused.len()), (0, 0));
    assert_eq!(dirs(&w, 1), Vec::<String>::new());
    assert_eq!(dirs(&w, 0), all);
    w.restart(1);
    settle(&mut w);
    assert_eq!((dirs(&w, 0).len(), dirs(&w, 1).len()), (3, 0));
    assert_eq!(check::someone_has_it(&w), Vec::<String>::new());
    assert_eq!(w.bring_back(1, &paths(&["trip"])), Some(true));
    settle(&mut w);
    all_have(&w, &all);
}

#[test]
fn an_ignored_folder_stays_out() {
    let mut w = world(2);
    let ignore = |p: &str| IgnoreSettings {
        patterns: vec![p.into()],
        defaults: false,
    };
    assert_eq!(w.set_ignores(0, ignore("private/")), Some(true));
    w.devices[0].fs.user_make_dir("private/in");
    w.devices[0].fs.user_make_dir("open");
    w.devices[1].fs.user_make_dir("private/theirs");
    settle(&mut w);
    assert_eq!(dirs(&w, 0), ["open", "private", "private/in"]);
    assert_eq!(dirs(&w, 1), ["open", "private", "private/theirs"]);
    // A pattern for files does not stop a folder, whatever its row is called.
    assert_eq!(w.set_ignores(0, ignore(".*")), Some(true));
    settle(&mut w);
    all_have(&w, &["open", "private", "private/in", "private/theirs"]);
}

/// With only ignored files in it, a folder is not empty and does not sync:
/// one that was deleted elsewhere would come back.
#[test]
fn a_folder_left_with_ignored_files_does_not_come_back() {
    let mut w = shared(2, &[("trip/a.jpg", b"a")], &[]);
    w.write(1, "trip/Thumbs.db", b"cache");
    settle(&mut w);
    w.devices[0].fs.user_remove_dir("trip");
    settle(&mut w);
    assert_eq!(dirs(&w, 0), Vec::<String>::new());
    assert_eq!(files(&w, 1).keys().collect::<Vec<_>>(), ["trip/Thumbs.db"]);
}

#[test]
fn send_only_and_receive_only_hold_for_folders_too() {
    let mut w = shared(2, &[], &["both"]);
    let set = |w: &mut World, mode| {
        assert_eq!(w.app_call(1, |e, t| e.set_direction(mode, t)), Some(true));
    };
    set(&mut w, Direction::ReceiveOnly { keep_deleted: true });
    w.devices[1].fs.user_make_dir("mine");
    w.devices[0].fs.user_make_dir("theirs");
    w.devices[0].fs.user_remove_dir("both");
    settle(&mut w);
    assert_eq!(dirs(&w, 0), ["theirs"]);
    assert_eq!(dirs(&w, 1), ["both", "mine", "theirs"]);
    assert_eq!(w.engine(1).status().unwrap().not_sent, 1);
    // Undo takes it away again, and brings one back that was deleted here.
    w.devices[1].fs.user_remove_dir("theirs");
    w.app_call(1, |e, t| e.undo_local(t));
    settle(&mut w);
    assert_eq!(dirs(&w, 1), ["both", "theirs"]);
    set(
        &mut w,
        Direction::ReceiveOnly {
            keep_deleted: false,
        },
    );
    settle(&mut w);
    assert_eq!(dirs(&w, 1), ["theirs"]);

    set(&mut w, Direction::SendOnly);
    w.devices[0].fs.user_make_dir("not here");
    w.devices[1].fs.user_make_dir("sent");
    settle(&mut w);
    assert_eq!(dirs(&w, 0), ["not here", "sent", "theirs"]);
    assert_eq!(dirs(&w, 1), ["sent", "theirs"]);
}

/// Both cannot be there, and only one of them has bytes to lose.
#[test]
fn a_folder_gives_way_to_a_file_of_its_name() {
    let mut w = shared(3, &[], &["both/in"]);
    let split = |w: &mut World| [(0, 1), (0, 2), (1, 2)].map(|(a, b)| w.set_link(a, b, false));
    split(&mut w);
    w.devices[0].fs.user_make_dir("notes");
    w.write(1, "notes", b"text");
    for d in 0..2 {
        w.scan(d);
    }
    settle(&mut w);
    all_have(&w, &["both", "both/in"]);
    assert_eq!(files(&w, 0)["notes"], b"text");
    // The folder became a file on one device.
    w.devices[2].fs.user_remove_dir("both");
    w.write(2, "both", b"file");
    settle(&mut w);
    all_have(&w, &[]);
    assert_eq!(files(&w, 0)["both"], b"file");
    // The device with the file never learns of the folder.
    w.devices[0].fs.user_make_dir("gone");
    settle(&mut w);
    assert_eq!(w.start_removal(1, &paths(&["gone"])), Some(true));
    settle(&mut w);
    w.write(1, "gone", b"new");
    settle(&mut w);
    all_have(&w, &[]);
    assert_eq!(files(&w, 0)["gone"], b"new");
}

#[test]
fn a_missing_drive_deletes_no_folder() {
    let mut w = shared(2, &[], &["a", "b/c"]);
    w.devices[1].fs.set_unplugged(true);
    w.scan(1);
    w.poll(1);
    settle(&mut w);
    all_have(&w, &["a", "b", "b/c"]);
}

/// Folders hold no data, so they neither trip the mass-change guard nor
/// make a mass delete of files look small.
#[test]
fn folders_do_not_count_for_the_mass_change_guard() {
    let mut w = world(2);
    for i in 0..60 {
        w.write(0, &format!("files/{i}"), b"1");
    }
    for i in 0..400 {
        w.devices[0].fs.user_make_dir(&format!("dirs/{i}"));
    }
    settle(&mut w);
    w.devices[0].fs.user_remove_dir("dirs");
    w.devices[0].fs.user_make_dir("dirs/1");
    settle(&mut w);
    assert_eq!(dirs(&w, 1), ["dirs", "dirs/1", "files"]);
    for i in 2..400 {
        w.devices[0].fs.user_make_dir(&format!("dirs/{i}"));
    }
    settle(&mut w);
    w.devices[0].fs.user_remove_dir("files");
    w.settle(false);
    assert_eq!(w.engine(1).status().unwrap().guard_waiting, Some(60));
    assert_eq!(files(&w, 1).len(), 60);
}

/// A version before 0.2.25 wrote the entry as a file. After its update the
/// file goes and the folder stays.
#[test]
fn a_mark_file_of_an_older_version_is_cleaned_up() {
    let mut w = shared(2, &[("trip/a", b"a")], &["empty"]);
    for d in ["empty", "trip", "alone"] {
        w.write(1, &dir_mark(d), b"");
    }
    settle(&mut w);
    all_have(&w, &["alone", "empty", "trip"]);
    assert_eq!(files(&w, 1).len(), 1);
    // The file does not hold a folder that goes.
    w.write(1, &dir_mark("empty"), b"");
    w.set_link(0, 1, true);
    assert_eq!(delete(&mut w, 0, &["empty"]), Some(true));
    settle(&mut w);
    all_have(&w, &["alone", "trip"]);
    // Somebody wrote in it: theirs to keep, and no business of sync.
    w.write(1, &dir_mark("trip"), b"text");
    settle(&mut w);
    assert_eq!(files(&w, 1)[&dir_mark("trip")], b"text");
    assert_eq!(files(&w, 0).len(), 1);
}

/// A folder that cannot be removed now, as another program has it open,
/// must not come back to the device that deleted it.
#[test]
fn a_folder_in_use_goes_later_and_does_not_come_back() {
    let mut w = shared(2, &[("trip/a", b"a")], &["empty"]);
    for d in ["trip", "empty"] {
        w.devices[1].fs.set_busy(d, true);
        w.devices[0].fs.user_remove_dir(d);
    }
    settle(&mut w);
    assert_eq!(dirs(&w, 0), Vec::<String>::new());
    assert_eq!(dirs(&w, 1), ["empty", "trip"]);
    for d in ["trip", "empty"] {
        w.devices[1].fs.set_busy(d, false);
    }
    settle(&mut w);
    all_have(&w, &[]);
}

/// A crash at each step, as an error and as a killed program.
#[test]
fn a_crash_on_the_way_loses_nothing() {
    for kill in [false, true] {
        for after in 1..30 {
            for d in 0..2 {
                let mut w = shared(2, &[("trip/a", b"a"), ("keep/b", b"b")], &["old/in"]);
                w.devices[0].fs.user_make_dir("new/in");
                w.devices[0].fs.user_remove_dir("old");
                w.devices[0].fs.user_remove_dir("trip");
                let fs = w.devices[d].fs.clone();
                if kill {
                    fs.arm_kill(after);
                } else {
                    fs.arm_crash(after);
                }
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    w.settle(false);
                }));
                if run.is_err() {
                    w.restart(d);
                }
                fs.disarm_crash();
                settle(&mut w);
                let what = format!("d{d}, kill {kill}, after {after}");
                assert_eq!(check::all(&w), Vec::<String>::new(), "{what}");
                assert_eq!(files(&w, 0).len(), 1, "{what}");
                assert!(dirs(&w, 1).contains(&"new/in".into()), "{what}");
            }
        }
    }
}

#[test]
fn random_folder_changes_keep_the_invariants() {
    let p = syncmax_sim::Params {
        dir_ops: true,
        move_ops: true,
        remove_ops: true,
        ..Default::default()
    };
    for seed in 0..15 {
        let r = syncmax_sim::run_seed(seed, &p);
        assert!(r.problems.is_empty(), "seed {seed}: {:#?}", r.problems);
    }
}

/// Folders and files of one name on three devices. Each of these went
/// round for ever: the devices with the file ended the folder, and another
/// one brought it back.
#[test]
fn a_clash_of_names_ends_on_three_devices() {
    use syncmax_sim::{Params, run_seed_world};
    let p = Params {
        dir_ops: true,
        move_ops: true,
        ..Params::default()
    };
    let app = Params {
        remove_ops: true,
        app_ops: true,
        ..p.clone()
    };
    let rules = Params {
        ignore_ops: true,
        direction_ops: true,
        ..p
    };
    for (seed, p) in [(20190, &app), (20209, &app), (30238, &rules)] {
        assert!(run_seed_world(seed, p).1, "seed {seed} did not settle");
    }
}
