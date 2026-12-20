//! Ignore patterns (D28) against the never-lose-data rules. Written before
//! the engine honoured the patterns, as the repo rule asks.
//!
//! Every test runs with the simulator's audit on: an engine call that
//! moves, replaces or re-times a path the device ignores is an I2
//! violation, which `check::all` reports.

use std::collections::BTreeMap;

use syncmax_engine::Direction::{ReceiveOnly, SendOnly, TwoWay};
use syncmax_engine::{Direction, IgnoreSettings};
use syncmax_sim::check;
use syncmax_sim::world::World;

const T0: i64 = 1_797_244_325_000_000_000; // 2026-12-14 10:32:05 UTC

fn world(devices: usize) -> World {
    let mut w = World::new(1, devices);
    for d in &mut w.devices {
        d.skew = 0;
    }
    w.now = T0;
    w.advance(0);
    w
}

fn settle(w: &mut World) {
    if !w.settle(false) {
        let status: Vec<_> = (0..w.devices.len())
            .map(|d| w.engine(d).status().unwrap())
            .collect();
        panic!("world did not settle: {status:#?}");
    }
}

fn files(w: &World, d: usize) -> BTreeMap<String, Vec<u8>> {
    w.devices[d].fs.user_files()
}

fn history_holds(w: &World, d: usize, data: &[u8]) -> bool {
    w.devices[d]
        .fs
        .all_files()
        .iter()
        .any(|(p, v)| p.starts_with(".syncmax/history/") && v == data)
}

/// No engine call touched an ignored path so far (I2).
fn untouched(w: &World) {
    let v = check::never_destroy(w);
    assert!(v.is_empty(), "{v:#?}");
}

fn assert_clean(w: &World) {
    let problems = check::all(w);
    assert!(problems.is_empty(), "{problems:#?}");
}

fn ignore(w: &mut World, d: usize, patterns: &[&str]) {
    let s = IgnoreSettings {
        patterns: patterns.iter().map(|p| p.to_string()).collect(),
        defaults: true,
    };
    assert_eq!(w.set_ignores(d, s), Some(true));
}

fn ignore_nothing(w: &mut World, d: usize) {
    let s = IgnoreSettings {
        patterns: Vec::new(),
        defaults: false,
    };
    assert_eq!(w.set_ignores(d, s), Some(true));
}

fn switch(w: &mut World, d: usize, mode: Direction) {
    assert_eq!(
        w.app_call(d, |e, now| e.set_direction(mode, now)),
        Some(true)
    );
}

const RECEIVE: Direction = ReceiveOnly {
    keep_deleted: false,
};

#[test]
fn ignored_paths_are_neither_sent_nor_applied() {
    let mut w = world(2);
    ignore(&mut w, 0, &["*.tmp", "node_modules/"]);
    w.write(0, "a.tmp", b"local scratch");
    w.write(0, "node_modules/m/index.js", b"local module");
    w.write(0, "b.txt", b"shared");
    w.write(1, "c.tmp", b"remote scratch");
    w.write(1, "node_modules/r/index.js", b"remote module");
    w.write(1, "Thumbs.db", b"remote thumbnails");
    settle(&mut w);
    untouched(&w);
    let d0: Vec<String> = files(&w, 0).into_keys().collect();
    let d1: Vec<String> = files(&w, 1).into_keys().collect();
    assert_eq!(d0, ["a.tmp", "b.txt", "node_modules/m/index.js"]);
    assert_eq!(
        d1,
        ["Thumbs.db", "b.txt", "c.tmp", "node_modules/r/index.js"]
    );
    let s = w.engine(0).status().unwrap();
    assert!(s.idle && s.needs == 0, "{s:?}");
    assert_eq!(s.ignored, 2, "a.tmp and the node_modules directory");
    assert_eq!(s.ignored_incoming, 2, "c.tmp and d1's module");
    assert_eq!(
        s.not_applied, 0,
        "ignored changes are not skipped by a direction"
    );
    // Thumbs.db is a default pattern on d1 too: nothing in d1's index.
    assert!(w.engine(1).index().get_file("Thumbs.db").unwrap().is_none());
    ignore_nothing(&mut w, 0);
    ignore_nothing(&mut w, 1);
    settle(&mut w);
    assert_eq!(files(&w, 0).len(), 6);
    assert_clean(&w);
}

#[test]
fn a_synced_file_that_becomes_ignored_stays_on_every_device() {
    let mut w = world(2);
    w.write(0, "x.tmp", b"v1");
    settle(&mut w);
    ignore(&mut w, 0, &["*.tmp"]);
    settle(&mut w);
    assert_eq!(files(&w, 1)["x.tmp"], b"v1", "not deleted elsewhere");
    w.write(1, "x.tmp", b"v2 from d1");
    settle(&mut w);
    assert_eq!(files(&w, 0)["x.tmp"], b"v1", "d1's change not applied here");
    w.devices[0].fs.user_delete("x.tmp");
    settle(&mut w);
    assert_eq!(files(&w, 1)["x.tmp"], b"v2 from d1", "delete not sent");
    untouched(&w);
    ignore_nothing(&mut w, 0);
    settle(&mut w);
    // The delete made while ignored meets d1's edit: edit beats delete.
    assert_eq!(files(&w, 0)["x.tmp"], b"v2 from d1");
    assert_clean(&w);
}

#[test]
fn a_file_that_stops_being_ignored_meets_the_conflict_rules() {
    let mut w = world(2);
    ignore(&mut w, 0, &["*.tmp"]);
    w.write(0, "x.tmp", b"mine");
    w.write(1, "x.tmp", b"theirs");
    settle(&mut w);
    assert_eq!(files(&w, 0)["x.tmp"], b"mine");
    ignore_nothing(&mut w, 0);
    settle(&mut w);
    let kept: Vec<Vec<u8>> = files(&w, 1).into_values().collect();
    assert_eq!(kept.len(), 2, "the path and a conflict copy");
    assert!(kept.contains(&b"mine".to_vec()) && kept.contains(&b"theirs".to_vec()));
    assert_clean(&w);
}

#[test]
fn an_edit_made_while_ignored_is_kept_when_a_newer_version_waits() {
    let mut w = world(2);
    w.write(0, "x.tmp", b"base");
    settle(&mut w);
    ignore(&mut w, 0, &["*.tmp"]);
    w.write(0, "x.tmp", b"edited while ignored");
    w.write(1, "x.tmp", b"edited on d1");
    settle(&mut w);
    ignore_nothing(&mut w, 0);
    settle(&mut w);
    let kept: Vec<Vec<u8>> = files(&w, 0).into_values().collect();
    assert!(kept.contains(&b"edited while ignored".to_vec()), "{kept:?}");
    assert!(kept.contains(&b"edited on d1".to_vec()), "{kept:?}");
    assert_clean(&w);
}

#[test]
fn a_directory_delete_leaves_the_ignored_files_in_it() {
    let mut w = world(2);
    w.write(0, "dir/d.txt", b"shared");
    settle(&mut w);
    ignore(&mut w, 1, &["*.tmp"]);
    w.write(1, "dir/x.tmp", b"ignored here");
    w.devices[0].fs.user_delete("dir/d.txt");
    settle(&mut w);
    untouched(&w);
    assert_eq!(files(&w, 1).into_keys().collect::<Vec<_>>(), ["dir/x.tmp"]);
    assert!(files(&w, 0).is_empty(), "x.tmp never left d1");
    assert!(history_holds(&w, 1, b"shared"));
    ignore_nothing(&mut w, 1);
    settle(&mut w);
    assert_clean(&w);
}

#[test]
fn make_the_others_match_leaves_ignored_paths_alone() {
    let mut w = world(2);
    switch(&mut w, 0, SendOnly);
    ignore(&mut w, 0, &["*.tmp"]);
    w.write(1, "x.tmp", b"theirs, ignored on d0");
    w.write(1, "y.txt", b"theirs, skipped by d0");
    settle(&mut w);
    assert_eq!(w.engine(0).status().unwrap().not_applied, 1);
    assert_eq!(w.app_call(0, |e, t| e.push_mine(t)), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 1)["x.tmp"], b"theirs, ignored on d0");
    assert!(!files(&w, 1).contains_key("y.txt"));
    assert!(history_holds(&w, 1, b"theirs, skipped by d0"));
    switch(&mut w, 0, TwoWay);
    ignore_nothing(&mut w, 0);
    settle(&mut w);
    assert_clean(&w);
}

#[test]
fn undo_and_release_skip_ignored_paths_until_they_stop_being_ignored() {
    let mut w = world(2);
    w.write(0, "x.tmp", b"base");
    settle(&mut w);
    switch(&mut w, 1, RECEIVE);
    w.write(1, "x.tmp", b"private edit");
    settle(&mut w);
    assert_eq!(w.engine(1).status().unwrap().not_sent, 1);
    ignore(&mut w, 1, &["*.tmp"]);
    assert_eq!(w.app_call(1, |e, t| e.undo_local(t)), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 1)["x.tmp"], b"private edit", "undo skips it");
    switch(&mut w, 1, TwoWay);
    settle(&mut w);
    assert_eq!(files(&w, 0)["x.tmp"], b"base", "not released while ignored");
    untouched(&w);
    ignore_nothing(&mut w, 1);
    settle(&mut w);
    assert_eq!(files(&w, 0)["x.tmp"], b"private edit");
    assert_eq!(w.engine(1).status().unwrap().not_sent, 0);
    assert_clean(&w);
}

#[test]
fn restore_over_an_ignored_path_is_refused() {
    let mut w = world(2);
    w.write(0, "x.tmp", b"one");
    settle(&mut w);
    w.write(1, "x.tmp", b"two");
    settle(&mut w);
    let id = w.engine(0).history(None).unwrap()[0].id;
    ignore(&mut w, 0, &["*.tmp"]);
    assert_eq!(w.app_call(0, |e, t| e.restore_over(id, t)), Some(false));
    assert_eq!(files(&w, 0)["x.tmp"], b"two");
    untouched(&w);
}

#[test]
fn a_bad_pattern_is_refused_and_changes_nothing() {
    let mut w = world(1);
    ignore(&mut w, 0, &["*.tmp"]);
    let bad = IgnoreSettings {
        patterns: vec!["[z-a".into()],
        defaults: false,
    };
    assert_eq!(w.set_ignores(0, bad), Some(false));
    assert_eq!(w.engine(0).ignores().settings().patterns, ["*.tmp"]);
}

#[test]
fn deletes_of_ignored_files_do_not_trip_the_mass_change_guard() {
    let mut w = world(2);
    for i in 0..300 {
        w.write(0, &format!("build/o{i}"), b"object");
    }
    w.write(0, "src.c", b"source");
    settle(&mut w);
    ignore(&mut w, 1, &["build/"]);
    for i in 0..300 {
        w.devices[0].fs.user_delete(&format!("build/o{i}"));
    }
    settle(&mut w);
    let s = w.engine(1).status().unwrap();
    assert_eq!(s.guard_waiting, None, "{s:?}");
    assert_eq!(files(&w, 1).len(), 301);
    ignore_nothing(&mut w, 1);
    assert!(w.settle(true));
    assert_clean(&w);
}

#[test]
fn the_ignore_settings_survive_a_restart() {
    let mut w = world(1);
    ignore(&mut w, 0, &["*.tmp"]);
    w.restart(0);
    assert_eq!(w.engine(0).ignores().settings().patterns, ["*.tmp"]);
    w.write(0, "a.tmp", b"x");
    w.scan(0);
    assert_eq!(w.engine(0).status().unwrap().ignored, 1);
}

/// Random seeds with ignore changes, alone and mixed with direction
/// changes and app actions.
#[test]
fn random_seeds_with_ignore_changes_hold_the_invariants() {
    for params in [
        syncmax_sim::Params {
            steps: 150,
            ignore_ops: true,
            ..Default::default()
        },
        syncmax_sim::Params {
            steps: 150,
            ignore_ops: true,
            direction_ops: true,
            app_ops: true,
            ..Default::default()
        },
    ] {
        for seed in 0..30 {
            let r = syncmax_sim::run_seed(seed, &params);
            assert!(r.problems.is_empty(), "seed {seed}: {:#?}", r.problems);
        }
    }
}

#[test]
fn a_conflict_copy_is_ignored_exactly_when_its_file_is() {
    let mut w = world(2);
    for d in 0..2 {
        ignore(&mut w, d, &["*.txt", "!a.txt"]);
    }
    w.write(0, "a.txt", b"mine");
    w.write(1, "a.txt", b"theirs");
    settle(&mut w);
    untouched(&w);
    for d in 0..2 {
        let kept: Vec<Vec<u8>> = files(&w, d).into_values().collect();
        assert!(kept.contains(&b"mine".to_vec()), "d{d}: {kept:?}");
        assert!(kept.contains(&b"theirs".to_vec()), "d{d}: {kept:?}");
    }
    let copy = files(&w, 0).into_keys().find(|p| p != "a.txt").unwrap();
    assert!(!w.engine(0).ignores().is_ignored(&copy), "{copy}");
    assert_clean(&w);
}
