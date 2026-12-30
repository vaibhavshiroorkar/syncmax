//! Delete a file everywhere, or remove it from one device only (D47). A
//! file removed here must never turn into a delete elsewhere, and it goes
//! only while another device has it.

use std::collections::BTreeMap;
use std::slice::from_ref;

use syncmax_engine::{Direction, IgnoreSettings, RemovalStatus};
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

fn files(w: &World, d: usize) -> BTreeMap<String, Vec<u8>> {
    w.devices[d].fs.user_files()
}

fn paths(p: &[&str]) -> Vec<String> {
    p.iter().map(|p| p.to_string()).collect()
}

fn remove(w: &mut World, d: usize, p: &[&str]) -> RemovalStatus {
    assert_eq!(w.start_removal(d, &paths(p)), Some(true));
    settle(w);
    w.engine(d).removal().unwrap()
}

fn delete(w: &mut World, d: usize, p: &[&str]) -> Option<bool> {
    let p = paths(p);
    w.app_call(d, |e, now| e.delete(&p, now))
}

fn clean(w: &World) {
    let bad = [check::never_destroy(w), check::someone_has_it(w)].concat();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn a_file_removed_here_stays_on_the_other_devices_and_comes_back() {
    let mut w = shared(3, &[("a.txt", b"photo"), ("dir/b", b"b"), ("dir/c", b"c")]);
    let r = remove(&mut w, 1, &["a.txt", "dir"]);
    assert_eq!(r.removed, ["a.txt", "dir/b", "dir/c"]);
    assert_eq!((r.waiting, r.refused.len()), (0, 0));
    assert!(files(&w, 1).is_empty());
    // Its space is free: nothing kept under .syncmax either.
    let kept = w.devices[1].fs.all_files();
    assert!(!kept.values().any(|b| b == b"photo"), "{kept:?}");
    for d in [0, 2] {
        assert_eq!(files(&w, d).len(), 3, "d{d}");
    }
    clean(&w);
    // Neither more scans nor a restart make a delete of it.
    w.restart(1);
    settle(&mut w);
    assert_eq!(files(&w, 0).len(), 3);

    assert_eq!(w.bring_back(1, &paths(&["a.txt", "dir"])), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 1), files(&w, 0));
    assert_eq!(check::all(&w), Vec::<String>::new());
}

#[test]
fn nothing_is_removed_without_a_device_that_has_it() {
    let mut w = shared(2, &[("a.txt", b"photo")]);
    w.set_link(0, 1, false);
    assert_eq!(w.start_removal(1, &paths(&["a.txt"])), Some(false));
    // Connected, but the other device has another version by now.
    w.set_link(0, 1, true);
    for _ in 0..3 {
        w.poll(0);
        w.poll(1);
        while w.deliver(0, 1) || w.deliver(1, 0) {}
    }
    w.advance(SECOND);
    w.write(0, "a.txt", b"edited, not scanned yet");
    assert_eq!(w.start_removal(1, &paths(&["a.txt"])), Some(true));
    w.poll(1);
    while w.deliver(0, 1) || w.deliver(1, 0) {}
    let r = w.engine(1).removal().unwrap();
    assert_eq!((r.waiting, r.removed.len(), r.refused.len()), (0, 0, 1));
    assert_eq!(files(&w, 1)["a.txt"], b"photo");
    settle(&mut w);
    assert_eq!(check::all(&w), Vec::<String>::new());
}

/// A phone cannot set the date of a file it receives, so until its next
/// scan the date differs from the index. The bytes decide.
#[test]
fn a_file_with_another_date_still_counts_as_the_same() {
    let mut w = shared(2, &[("a.txt", b"photo"), ("b.txt", b"b")]);
    w.advance(SECOND);
    for d in 0..2 {
        w.write(d, "a.txt", b"photo");
        w.write(d, "b.txt", b"b");
    }
    assert_eq!(w.start_removal(1, &paths(&["a.txt"])), Some(true));
    w.poll(1);
    while w.deliver(0, 1) || w.deliver(1, 0) {}
    assert_eq!(w.engine(1).removal().unwrap().removed, ["a.txt"]);
    assert_eq!(delete(&mut w, 1, &["b.txt"]), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 0).into_keys().collect::<Vec<_>>(), ["a.txt"]);
    clean(&w);
}

#[test]
fn a_device_that_goes_away_before_it_answers_keeps_the_file_here() {
    let mut w = shared(2, &[("a.txt", b"photo")]);
    assert_eq!(w.start_removal(1, &paths(&["a.txt"])), Some(true));
    w.poll(1);
    assert_eq!(w.engine(1).removal().unwrap().waiting, 1);
    w.set_link(0, 1, false);
    let r = w.engine(1).removal().unwrap();
    assert_eq!((r.waiting, r.refused.len()), (0, 1));
    settle(&mut w);
    assert_eq!(files(&w, 1).len(), 1);
}

/// Devices that all remove the same file at once, with their questions and
/// answers in many random orders: one copy always stays.
#[test]
fn devices_that_remove_the_same_file_at_once_never_drop_the_last_copy() {
    for n in [2usize, 3] {
        for seed in 0..150u64 {
            let mut w = shared(n, &[("a.txt", b"photo")]);
            let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
            let mut started = vec![false; n];
            for _ in 0..80 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let d = (x >> 8) as usize % n;
                let e = (d + 1 + (x >> 20) as usize % (n - 1)) % n;
                match (x >> 32) % 6 {
                    0 if !started[d] => {
                        started[d] = true;
                        w.start_removal(d, &paths(&["a.txt"]));
                    }
                    1 | 2 => w.poll(d),
                    _ => {
                        w.deliver(d, e);
                    }
                }
                let copies = (0..n).filter(|&d| !files(&w, d).is_empty()).count();
                assert!(
                    copies > 0,
                    "{n} devices, seed {seed}: the last copy is gone"
                );
            }
            settle(&mut w);
            clean(&w);
            for d in 0..n {
                w.bring_back_all(d);
            }
            settle(&mut w);
            assert_eq!(check::all(&w), Vec::<String>::new(), "seed {seed}");
        }
    }
}

#[test]
fn a_crash_at_any_step_of_a_removal_deletes_nothing_elsewhere() {
    let (mut removed, mut kills) = (0, 0);
    for after in 1..16 {
        let mut w = shared(2, &[("a.txt", b"photo"), ("dir/b", b"b")]);
        assert_eq!(w.start_removal(1, &paths(&["a.txt", "dir"])), Some(true));
        w.poll(1);
        while w.deliver(1, 0) {}
        w.devices[1].fs.arm_kill(after);
        // The panic is the kill itself: nothing after it runs.
        let run = std::panic::AssertUnwindSafe(|| while w.deliver(0, 1) {});
        let killed = std::panic::catch_unwind(run).is_err();
        w.restart(1);
        kills += u32::from(killed);
        settle(&mut w);
        assert_eq!(files(&w, 0).len(), 2, "crash after {after}");
        clean(&w);
        removed += w.away(1).len();
        w.bring_back_all(1);
        settle(&mut w);
        assert_eq!(check::all(&w), Vec::<String>::new(), "crash after {after}");
    }
    assert!(removed > 0, "no crash point came after a removal");
    assert!(
        kills > 5 && kills < 15,
        "{kills} kills do not cover every step"
    );
}

#[test]
fn a_newer_version_is_noted_and_a_delete_elsewhere_ends_it() {
    let mut w = shared(2, &[("a.txt", b"one"), ("b.txt", b"two")]);
    remove(&mut w, 1, &["a.txt", "b.txt"]);
    w.advance(SECOND);
    w.write(0, "a.txt", b"one, edited");
    w.devices[0].fs.user_delete("b.txt");
    settle(&mut w);
    assert!(files(&w, 1).is_empty(), "nothing is fetched for them");
    assert_eq!(w.away(1), ["a.txt"]);
    let s = w.engine(1).status().unwrap();
    assert!(s.idle && s.needs == 0, "{s:?}");
    w.bring_back_all(1);
    settle(&mut w);
    assert_eq!(files(&w, 1)["a.txt"], b"one, edited");
    assert_eq!(check::all(&w), Vec::<String>::new());
}

#[test]
fn an_edit_while_a_file_is_on_its_way_back_arrives_instead() {
    let mut w = shared(2, &[("a.txt", b"one")]);
    remove(&mut w, 1, &["a.txt"]);
    w.set_link(0, 1, false);
    w.bring_back_all(1);
    w.advance(SECOND);
    w.write(0, "a.txt", b"two");
    settle(&mut w);
    assert_eq!(files(&w, 1)["a.txt"], b"two");
    assert_eq!(check::all(&w), Vec::<String>::new());
}

#[test]
fn a_file_put_back_by_hand_is_that_file_again() {
    let mut w = shared(3, &[("a.txt", b"photo"), ("b.txt", b"b")]);
    remove(&mut w, 1, &["a.txt", "b.txt"]);
    w.write(1, "a.txt", b"photo");
    w.write(1, "b.txt", b"another b");
    settle(&mut w);
    assert!(w.away(1).is_empty());
    assert_eq!(files(&w, 0)["b.txt"], b"another b");
    assert_eq!(check::all(&w), Vec::<String>::new());
    // d1 can stand in for the others again.
    remove(&mut w, 0, &["a.txt"]);
    remove(&mut w, 2, &["a.txt"]);
    assert_eq!(files(&w, 1)["a.txt"], b"photo");
    clean(&w);
    // And the last one cannot go.
    let r = remove(&mut w, 1, &["a.txt"]);
    assert_eq!((r.removed.len(), r.refused.len()), (0, 1));
}

#[test]
fn edits_made_apart_are_settled_by_the_devices_that_have_the_file() {
    let mut w = shared(3, &[("a.txt", b"one")]);
    remove(&mut w, 2, &["a.txt"]);
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        w.set_link(a, b, false);
    }
    w.write(0, "a.txt", b"mine");
    w.scan(0);
    w.advance(SECOND);
    w.write(1, "a.txt", b"theirs");
    w.scan(1);
    settle(&mut w);
    clean(&w);
    w.bring_back_all(2);
    settle(&mut w);
    let kept: Vec<Vec<u8>> = files(&w, 2).into_values().collect();
    assert!(kept.contains(&b"mine".to_vec()) && kept.contains(&b"theirs".to_vec()));
    assert_eq!(check::all(&w), Vec::<String>::new());
}

#[test]
fn delete_everywhere_keeps_a_copy_in_every_history() {
    let mut w = shared(3, &[("a.txt", b"photo"), ("dir/b", b"b"), ("keep", b"k")]);
    remove(&mut w, 1, &["a.txt"]);
    assert_eq!(delete(&mut w, 0, &["a.txt", "dir"]), Some(true));
    settle(&mut w);
    for d in 0..3 {
        assert_eq!(files(&w, d).into_keys().collect::<Vec<_>>(), ["keep"]);
        let kept = w.engine(d).history(None).unwrap();
        assert_eq!(kept.len(), if d == 1 { 1 } else { 2 }, "d{d}: {kept:?}");
    }
    let id = w.engine(0).history(Some("a.txt")).unwrap()[0].id;
    assert_eq!(w.app_call(0, |e, now| e.restore_over(id, now)), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 1)["a.txt"], b"photo");
    assert_eq!(check::all(&w), Vec::<String>::new());
}

#[test]
fn a_file_removed_here_can_still_be_deleted_everywhere() {
    let mut w = shared(2, &[("a.txt", b"photo")]);
    remove(&mut w, 1, &["a.txt"]);
    assert_eq!(delete(&mut w, 1, &["a.txt"]), Some(true));
    settle(&mut w);
    assert!(files(&w, 0).is_empty());
    assert_eq!(w.engine(0).history(None).unwrap().len(), 1);
    assert_eq!(check::all(&w), Vec::<String>::new());
}

#[test]
fn a_missing_folder_refuses_both() {
    let mut w = shared(2, &[("a.txt", b"photo")]);
    w.devices[1].fs.set_unplugged(true);
    assert_eq!(delete(&mut w, 1, &["a.txt"]), Some(false));
    assert_eq!(w.start_removal(1, &paths(&["a.txt"])), Some(false));
    w.devices[1].fs.set_unplugged(false);
    settle(&mut w);
    assert_eq!(files(&w, 0).len(), 1);
    assert_eq!(check::all(&w), Vec::<String>::new());
}

#[test]
fn a_crash_at_any_step_of_a_delete_loses_no_bytes() {
    for after in 1..12 {
        let mut w = shared(2, &[("a.txt", b"photo")]);
        w.set_link(0, 1, false);
        w.devices[0].fs.arm_crash(after);
        delete(&mut w, 0, &["a.txt"]);
        w.devices[0].fs.disarm_crash();
        assert!(
            w.devices[0].fs.all_files().values().any(|b| b == b"photo"),
            "crash after {after}"
        );
        settle(&mut w);
        assert_eq!(check::all(&w), Vec::<String>::new(), "crash after {after}");
    }
}

#[test]
fn directions_and_ignored_files_refuse_what_would_not_work() {
    let mut w = shared(2, &[("a.txt", b"photo"), ("b.tmp", b"b")]);
    let receive = Direction::ReceiveOnly {
        keep_deleted: false,
    };
    w.app_call(1, |e, now| e.set_direction(receive, now));
    assert_eq!(delete(&mut w, 1, &["a.txt"]), Some(false));
    // Freeing space on a device that only receives is fine.
    assert_eq!(remove(&mut w, 1, &["a.txt"]).removed, ["a.txt"]);
    settle(&mut w);
    w.bring_back_all(1);
    settle(&mut w);
    assert_eq!(files(&w, 1).len(), 2);
    w.app_call(1, |e, now| e.set_direction(Direction::SendOnly, now));
    assert_eq!(w.start_removal(1, &paths(&["a.txt"])), Some(false));
    w.app_call(1, |e, now| e.set_direction(Direction::TwoWay, now));
    w.set_ignores(
        1,
        IgnoreSettings {
            patterns: vec!["*.tmp".into()],
            defaults: false,
        },
    );
    let r = remove(&mut w, 1, &["b.tmp"]);
    assert_eq!((r.removed.len(), r.refused.len()), (0, 1));
    // Nor does a device that ignores the file vouch for it.
    let r = remove(&mut w, 0, &["b.tmp"]);
    assert_eq!((r.removed.len(), r.refused.len()), (0, 1));
    assert!(check::never_destroy(&w).is_empty());
}

#[test]
fn random_seeds_with_removals_hold_the_invariants() {
    let base = syncmax_sim::Params {
        steps: 200,
        remove_ops: true,
        ..Default::default()
    };
    let cloud = syncmax_sim::Params {
        steps: 150,
        cloud: syncmax_sim::CloudMode::Mixed,
        gc_devices: 1,
        ..base.clone()
    };
    let apps = syncmax_sim::Params {
        app_ops: true,
        ..base.clone()
    };
    let mut back = 0;
    for (params, seeds) in [(base, 15), (apps, 15), (cloud, 5)] {
        for seed in 0..seeds {
            let r = syncmax_sim::run_seed(seed, &params);
            assert!(r.problems.is_empty(), "seed {seed}: {:#?}", r.problems);
            back += r.stats.brought_back;
        }
    }
    assert!(back > 10, "only {back} files were removed and brought back");
}

/// Sync over the links that are up; [`settle`] brings all of them up.
fn sync_linked(w: &mut World) {
    for _ in 0..40 {
        w.advance(1_000_000);
        for d in 0..w.devices.len() {
            w.scan(d);
            w.poll(d);
        }
        for i in 0..w.devices.len() {
            for j in 0..w.devices.len() {
                while i != j && w.deliver(i, j) {}
            }
        }
    }
}

/// The same conflict can come twice. If its copy was removed from this
/// device in between, recording that copy again made a version that no
/// device had the bytes of.
#[test]
fn a_conflict_that_comes_again_leaves_a_removed_copy_alone() {
    let mut w = world(3);
    // This device's edits are the newer ones, so they win.
    w.devices[1].skew = 600 * SECOND;
    w.advance(0);
    w.write(2, "x", b"loses");
    w.write(1, "x", b"wins");
    w.set_link(0, 2, true);
    sync_linked(&mut w);
    w.set_link(0, 2, false);
    w.set_link(0, 1, true);
    sync_linked(&mut w);
    let copy = files(&w, 1).into_keys().find(|p| p.contains("conflict"));
    let copy = copy.expect("a conflict copy");
    assert_eq!(files(&w, 0)[&copy], b"loses");
    assert_eq!(w.start_removal(1, from_ref(&copy)), Some(true));
    sync_linked(&mut w);
    assert_eq!(w.away(1), from_ref(&copy));

    // The device that lost writes the same bytes again, not knowing.
    w.set_link(0, 1, false);
    for bytes in [&b"between"[..], b"loses"] {
        w.advance(SECOND);
        w.write(2, "x", bytes);
        w.scan(2);
    }
    w.set_link(1, 2, true);
    sync_linked(&mut w);
    settle(&mut w);
    assert_eq!(w.away(1), from_ref(&copy));
    for d in [0, 2] {
        assert_eq!(files(&w, d)[&copy], b"loses");
    }
    let state = |d| w.engine(d).status().unwrap().state_hash;
    assert_eq!((state(0), state(0)), (state(1), state(2)));
}
