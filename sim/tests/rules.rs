//! Scripted tests, one or more per never-lose-data rule in ARCHITECTURE.
//! They drive the real engine through the simulator, with clock skew off so
//! names and tie-breaks are predictable.

use syncmax_engine::{Keep, ScanReport};
use syncmax_sim::check;
use syncmax_sim::world::{Call, World};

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

fn noise(seed: u8, len: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_7f4a_7c15u64 ^ u64::from(seed);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

fn settle(w: &mut World) {
    if !w.settle(false) {
        let status: Vec<_> = (0..w.devices.len())
            .map(|d| w.engine(d).status().unwrap())
            .collect();
        panic!("world did not settle: {status:#?}");
    }
}

fn files(w: &World, d: usize) -> std::collections::BTreeMap<String, Vec<u8>> {
    w.devices[d].fs.user_files()
}

fn history_holds(w: &World, d: usize, data: &[u8]) -> bool {
    w.devices[d]
        .fs
        .all_files()
        .iter()
        .any(|(p, v)| p.starts_with(".syncmax/history/") && v == data)
}

fn assert_clean(w: &World) {
    let problems = check::all(w);
    assert!(problems.is_empty(), "{problems:#?}");
}

fn partition(w: &mut World) {
    w.set_link(0, 1, false);
}

#[test]
fn first_sync_copies_every_file() {
    let mut w = world(2);
    w.write(0, "a.txt", b"hello");
    w.write(0, "dir/big.bin", &noise(1, 300_000));
    settle(&mut w);
    assert_eq!(files(&w, 0), files(&w, 1));
    assert_eq!(files(&w, 1).len(), 2);
    assert_clean(&w);
}

#[test]
fn rule_1_2_replaced_version_goes_to_history() {
    let mut w = world(2);
    w.write(0, "x", b"version one");
    settle(&mut w);
    w.advance(1_000_000_000);
    w.write(0, "x", b"version two, longer");
    settle(&mut w);
    assert_eq!(files(&w, 1)["x"], b"version two, longer");
    assert!(history_holds(&w, 1, b"version one"));
    assert_clean(&w);
}

#[test]
fn rule_2_deleted_file_goes_to_history() {
    let mut w = world(2);
    w.write(0, "x", b"keep me");
    settle(&mut w);
    w.devices[0].fs.user_delete("x");
    settle(&mut w);
    assert!(!files(&w, 1).contains_key("x"));
    assert!(history_holds(&w, 1, b"keep me"));
    assert_eq!(w.engine(1).index().history(Some("x")).unwrap().len(), 1);
    assert_clean(&w);
}

#[test]
fn rule_3_edit_beats_delete() {
    for deleter in [0, 1] {
        let mut w = world(2);
        w.write(0, "x", b"base");
        settle(&mut w);
        partition(&mut w);
        w.advance(1_000_000_000);
        w.devices[deleter].fs.user_delete("x");
        w.write(1 - deleter, "x", b"edited while the other side deleted");
        w.scan(0);
        w.scan(1);
        settle(&mut w);
        for d in 0..2 {
            assert_eq!(files(&w, d)["x"], b"edited while the other side deleted");
        }
        assert_clean(&w);
    }
}

#[test]
fn rule_4_concurrent_edits_keep_both() {
    let mut w = world(2);
    w.write(0, "dir/x.txt", b"base");
    settle(&mut w);
    partition(&mut w);
    w.write(0, "dir/x.txt", b"from d0, earlier");
    w.advance(5_000_000_000);
    w.write(1, "dir/x.txt", b"from d1, later");
    w.scan(0);
    w.scan(1);
    settle(&mut w);
    // The later mtime stays at the path; the other becomes a named copy.
    let copy = "dir/x (conflict, d0, 2026-12-14 1032).txt";
    for d in 0..2 {
        let f = files(&w, d);
        assert_eq!(
            f["dir/x.txt"],
            b"from d1, later",
            "device {d}: {:?}",
            f.keys()
        );
        assert_eq!(f[copy], b"from d0, earlier", "device {d}");
    }
    assert_clean(&w);
}

#[test]
fn rule_5_mass_change_guard_holds_big_deletes() {
    let mut w = world(2);
    for i in 0..100 {
        w.write(0, &format!("f{i:03}"), &noise(i as u8, 100 + i));
    }
    settle(&mut w);
    for i in 0..60 {
        w.devices[0].fs.user_delete(&format!("f{i:03}"));
    }
    w.settle(false);
    assert_eq!(files(&w, 1).len(), 100, "guard must hold the deletes");
    assert_eq!(w.engine(1).status().unwrap().guard_waiting, Some(60));
    let held = w.engine(1).guarded(3).unwrap().unwrap();
    assert_eq!((held.deletes, held.edits), (60, 0));
    assert_eq!(
        held.files,
        [("f000", true), ("f001", true), ("f002", true)].map(|(p, d)| (p.to_string(), d))
    );
    assert!(w.engine_mut(1).approve_guard(60));
    settle(&mut w);
    assert_eq!(files(&w, 1).len(), 40);
    assert!(w.engine(1).guarded(3).unwrap().is_none());
    assert!(
        !w.engine_mut(1).approve_guard(60),
        "nothing left to approve"
    );
    // Every deleted file can come back.
    for i in 0..60 {
        assert!(history_holds(&w, 1, &noise(i as u8, 100 + i)));
    }
    assert_clean(&w);
}

#[test]
fn rule_5_approves_only_what_the_user_saw() {
    let mut w = world(2);
    for i in 0..200 {
        w.write(0, &format!("f{i:03}"), &noise(i as u8, 100 + i));
    }
    settle(&mut w);
    for i in 0..60 {
        w.devices[0].fs.user_delete(&format!("f{i:03}"));
    }
    w.settle(false);
    let seen = w.engine(1).status().unwrap().guard_waiting.unwrap();
    // More deletes arrive while the user reads the list.
    for i in 60..130 {
        w.devices[0].fs.user_delete(&format!("f{i:03}"));
    }
    w.settle(false);
    assert!(w.engine_mut(1).approve_guard(seen));
    w.settle(false);
    assert_eq!(files(&w, 1).len(), 200, "70 of them were never shown");
    assert_eq!(w.engine(1).status().unwrap().guard_waiting, Some(130));
    assert!(w.engine_mut(1).approve_guard(130));
    settle(&mut w);
    assert_eq!(files(&w, 1).len(), 70);
    assert_clean(&w);
}

/// d1 has approved 60 deletes and 30 edits, applied the deletes and still
/// waits for the edits' data, since the link is down.
fn half_done_approval() -> World {
    let mut w = world(2);
    for i in 0..200 {
        w.write(0, &format!("f{i:03}"), &noise(i as u8, 100 + i));
    }
    settle(&mut w);
    for i in 0..60 {
        w.devices[0].fs.user_delete(&format!("f{i:03}"));
    }
    w.advance(1_000_000_000);
    for i in 60..90 {
        w.write(0, &format!("f{i:03}"), &noise(i as u8, 5000 + i));
    }
    w.settle(false);
    assert_eq!(w.engine(1).status().unwrap().guard_waiting, Some(90));
    partition(&mut w);
    let held = w.engine(1).guarded(100).unwrap().unwrap();
    assert_eq!((held.deletes, held.edits, held.files.len()), (60, 30, 90));
    assert!(w.engine_mut(1).approve_guard(90));
    for _ in 0..5 {
        w.poll(1);
    }
    assert_eq!(files(&w, 1).len(), 140, "the approved deletes went ahead");
    w
}

#[test]
fn rule_5_an_approval_does_not_cover_later_deletes() {
    let mut w = half_done_approval();
    for i in 100..160 {
        w.devices[0].fs.user_delete(&format!("f{i:03}"));
    }
    w.scan(0);
    w.settle(false);
    assert_eq!(
        files(&w, 1).len(),
        140,
        "the new deletes were never approved"
    );
    assert!(w.engine(1).status().unwrap().guard_waiting.is_some());
}

#[test]
fn rule_5_a_small_change_does_not_ask_again() {
    let mut w = half_done_approval();
    w.advance(1_000_000_000);
    w.write(0, "f199", b"one more edit while the approved ones arrive");
    w.scan(0);
    settle(&mut w);
    assert_eq!(files(&w, 0), files(&w, 1));
    assert_clean(&w);
}

#[test]
fn rule_6_missing_folder_is_not_everything_deleted() {
    let mut w = world(2);
    for i in 0..5 {
        w.write(0, &format!("f{i}"), &noise(i, 500));
    }
    settle(&mut w);
    // The user (or an unplugged drive) leaves an empty folder: marker gone too.
    for p in w.devices[0].fs.all_files().into_keys() {
        w.devices[0].fs.user_delete(&p);
    }
    let report = match w.call(0, |e, now| e.scan(now)) {
        Call::Done(r) => r,
        Call::Crashed => unreachable!(),
    };
    let ScanReport {
        changed, stopped, ..
    } = report;
    assert!(stopped && changed.is_empty());
    w.settle(false);
    assert_eq!(files(&w, 1).len(), 5, "nothing may be deleted on d1");
    assert!(w.engine(0).status().unwrap().stopped.is_some());
}

#[test]
fn rule_7_windows_names_are_held_back() {
    let mut w = world(2);
    w.set_windows_names(1, true);
    w.write(0, "CON.txt", b"legal on Linux");
    w.write(0, "fine.txt", b"ok");
    w.settle(false);
    assert_eq!(files(&w, 1).keys().collect::<Vec<_>>(), ["fine.txt"]);
    let held = w.engine(1).status().unwrap().held;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].0, "CON.txt");
}

#[test]
fn corrupted_chunks_are_never_written() {
    let mut w = world(2);
    w.corrupt_rate = 0.3;
    let data = noise(7, 400_000);
    w.write(0, "big", &data);
    settle(&mut w);
    assert!(w.stats.corruptions > 0);
    assert_eq!(files(&w, 1)["big"], data);
    assert_clean(&w);
}

#[test]
fn rename_moves_no_chunk_data() {
    let mut w = world(2);
    w.write(0, "dir/big", &noise(3, 500_000));
    settle(&mut w);
    let before = w.stats.chunk_bytes;
    assert!(w.devices[0].fs.user_rename("dir/big", "moved/big"));
    settle(&mut w);
    assert!(files(&w, 1).contains_key("moved/big"));
    assert_eq!(
        w.stats.chunk_bytes, before,
        "a rename must reuse local chunks"
    );
    assert_clean(&w);
}

#[test]
fn small_edit_sends_only_nearby_chunks() {
    let mut w = world(2);
    let mut data = noise(4, 4 << 20);
    w.write(0, "big", &data);
    settle(&mut w);
    let (chunks0, wire0) = (w.stats.chunk_bytes, w.stats.wire_bytes);
    let mid = data.len() / 2;
    data[mid..mid + 4096].copy_from_slice(&noise(5, 4096));
    w.write(0, "big", &data);
    settle(&mut w);
    let (chunks, wire) = (w.stats.chunk_bytes - chunks0, w.stats.wire_bytes - wire0);
    assert!(chunks <= 3 * 128 * 1024, "chunk bytes {chunks}");
    assert!(
        wire < chunks + 8_000,
        "list and index overhead {}",
        wire - chunks
    );
    assert_eq!(files(&w, 1)["big"], data);
    assert_clean(&w);
}

#[test]
fn crash_at_any_point_of_an_apply_recovers() {
    for after in 1..60 {
        eprintln!("crash after {after}");
        let mut w = world(2);
        w.write(0, "a", &noise(1, 200_000));
        w.write(0, "b", b"small");
        settle(&mut w);
        w.write(0, "a", &noise(2, 210_000));
        w.devices[0].fs.user_delete("b");
        w.devices[1].fs.arm_crash(after);
        w.settle(false);
        settle(&mut w);
        let problems = check::all(&w);
        assert!(problems.is_empty(), "crash after {after}: {problems:#?}");
    }
}

/// New files complete in batches (fsync, check and move, then one index
/// commit). A crash at any call of such a batch must lose nothing and must
/// leave no half-placed file behind once the world settles.
#[test]
fn crash_at_any_point_of_a_first_sync_batch_recovers() {
    for after in 1..160 {
        let mut w = world(2);
        for i in 0..8u8 {
            let dir = if i % 2 == 0 { "d1" } else { "d2/sub" };
            w.write(
                0,
                &format!("{dir}/f{i}.txt"),
                &noise(i, 100 + usize::from(i) * 50),
            );
        }
        w.devices[1].fs.arm_crash(after);
        w.settle(false);
        settle(&mut w);
        assert_eq!(files(&w, 0), files(&w, 1), "crash after {after}");
        // No conflict copies: a placed file the index missed is the same
        // content, not a concurrent edit.
        assert_eq!(files(&w, 1).len(), 8, "crash after {after}");
        let problems = check::all(&w);
        assert!(problems.is_empty(), "crash after {after}: {problems:#?}");
    }
}

#[test]
fn random_seeds_hold_the_invariants() {
    let params = syncmax_sim::Params {
        steps: 150,
        ..Default::default()
    };
    for seed in 0..40 {
        let r = syncmax_sim::run_seed(seed, &params);
        assert!(r.problems.is_empty(), "seed {seed}: {:#?}", r.problems);
    }
}

/// Seeds 1382 and 1717: a crash fired inside `disconnected`, which the
/// simulator called outside its crash handling. The device restarted later,
/// in the middle of settling, and took a link down with it.
#[test]
fn crash_during_disconnect_keeps_links_whole() {
    for seed in [1382, 1717] {
        let r = syncmax_sim::run_seed(seed, &syncmax_sim::Params::default());
        assert!(r.problems.is_empty(), "seed {seed}: {:#?}", r.problems);
    }
}

/// Seeds 10741, 14884, 16021, 17050 and 18205: a peer answered "missing"
/// for a file's chunks, the device set the file aside until that peer's
/// index moved on, and once the world settled it never did (PENDING M2 5b).
#[test]
fn set_aside_files_retry_and_converge() {
    let mut failed = Vec::new();
    for seed in [10741, 14884, 16021, 17050, 18205] {
        let r = syncmax_sim::run_seed(seed, &syncmax_sim::Params::default());
        if !r.problems.is_empty() {
            failed.push((seed, r.problems));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Poll every device and deliver every frame, `rounds` times, with no scans.
fn pump(w: &mut World, rounds: usize) {
    let n = w.devices.len();
    for _ in 0..rounds {
        w.advance(1_000_000);
        for d in 0..n {
            w.poll(d);
        }
        while w.queued() > 0 {
            for i in 0..n {
                for j in 0..n {
                    if i != j {
                        while w.deliver(i, j) {}
                    }
                }
            }
        }
    }
}

/// d1 announced `f` to d2, then lost it from disk before scanning, so it
/// answers "missing". d0 still holds `f`: d2 must fetch it from d0 instead
/// of waiting for d1 to rescan.
#[test]
fn set_aside_file_is_fetched_from_another_peer() {
    let mut w = world(3);
    let data = noise(7, 200_000);
    w.write(0, "f.bin", &data);
    w.scan(0);
    w.set_link(0, 1, true);
    pump(&mut w, 10);
    assert_eq!(files(&w, 1).get("f.bin"), Some(&data));

    w.devices[1].fs.user_delete("f.bin");
    w.set_link(1, 2, true);
    pump(&mut w, 10);
    assert!(files(&w, 2).is_empty(), "d1 cannot serve f.bin");

    w.set_link(0, 2, true);
    pump(&mut w, 10);
    assert_eq!(files(&w, 2).get("f.bin"), Some(&data));
}

// User actions from the app (plans/history-and-conflicts.md): restoring a
// kept version and resolving a conflict move files, so each is checked
// against rules 1, 2 and 4 like the engine's own writes.

const COPY: &str = "dir/x (conflict, d0, 2026-12-14 1032).txt";

/// Rule 4's world: d1's later edit holds `dir/x.txt`, d0's is the copy.
fn conflict_world() -> World {
    let mut w = world(2);
    w.write(0, "dir/x.txt", b"base");
    settle(&mut w);
    partition(&mut w);
    w.write(0, "dir/x.txt", b"from d0, earlier");
    w.advance(5_000_000_000);
    w.write(1, "dir/x.txt", b"from d1, later");
    w.scan(0);
    w.scan(1);
    settle(&mut w);
    w.advance(60_000_000_000);
    w
}

fn resolve(w: &mut World, d: usize, keep: Keep) {
    assert_eq!(
        w.app_call(d, |e, now| e.resolve(COPY, keep, now)),
        Some(true)
    );
    settle(w);
    for d in 0..w.devices.len() {
        assert!(w.engine(d).conflicts().unwrap().is_empty(), "device {d}");
    }
    assert_clean(w);
}

#[test]
fn open_conflicts_are_listed_on_every_device() {
    let w = conflict_world();
    for d in 0..2 {
        let c = w.engine(d).conflicts().unwrap();
        assert_eq!(c.len(), 1, "device {d}");
        assert_eq!(c[0].path, "dir/x.txt");
        assert_eq!(c[0].copy.path, COPY);
        assert_eq!(c[0].copy_device, "d0");
        let current = c[0].current.as_ref().expect("file at the path");
        assert_eq!(current.size, b"from d1, later".len() as u64);
    }
}

#[test]
fn rule_4_keep_the_file_at_the_path_moves_the_copy_to_history() {
    for d in [0, 1] {
        let mut w = conflict_world();
        resolve(&mut w, d, Keep::Current);
        for e in 0..2 {
            let f = files(&w, e);
            assert_eq!(f["dir/x.txt"], b"from d1, later", "resolved on {d}");
            assert!(!f.contains_key(COPY));
            assert!(history_holds(&w, e, b"from d0, earlier"), "device {e}");
        }
    }
}

#[test]
fn rule_4_keep_the_copy_moves_the_other_to_history() {
    for d in [0, 1] {
        let mut w = conflict_world();
        resolve(&mut w, d, Keep::Copy);
        for e in 0..2 {
            let f = files(&w, e);
            assert_eq!(f["dir/x.txt"], b"from d0, earlier", "resolved on {d}");
            assert!(!f.contains_key(COPY));
            assert!(history_holds(&w, e, b"from d1, later"), "device {e}");
        }
    }
}

#[test]
fn rule_4_keep_both_renames_the_copy() {
    let mut w = conflict_world();
    resolve(&mut w, 1, Keep::Both);
    for e in 0..2 {
        let f = files(&w, e);
        assert_eq!(f["dir/x.txt"], b"from d1, later");
        assert_eq!(f["dir/x (2).txt"], b"from d0, earlier");
        assert_eq!(f.len(), 2, "device {e}: {:?}", f.keys());
    }
}

#[test]
fn rule_4_keep_the_copy_when_the_path_was_deleted() {
    let mut w = conflict_world();
    w.devices[0].fs.user_delete("dir/x.txt");
    settle(&mut w);
    let c = w.engine(1).conflicts().unwrap();
    assert!(c[0].current.is_none());
    resolve(&mut w, 1, Keep::Copy);
    for e in 0..2 {
        let f = files(&w, e);
        assert_eq!(f["dir/x.txt"], b"from d0, earlier");
        assert_eq!(f.len(), 1);
    }
}

#[test]
fn rule_2_restore_keeps_the_current_file_in_history() {
    let mut w = world(2);
    w.write(0, "x", b"version one");
    settle(&mut w);
    w.advance(1_000_000_000);
    w.write(0, "x", b"version two, longer");
    settle(&mut w);
    let id = w.engine(1).history(Some("x")).unwrap()[0].id;
    assert_eq!(w.app_call(1, |e, now| e.restore_over(id, now)), Some(true));
    settle(&mut w);
    for d in 0..2 {
        assert_eq!(files(&w, d)["x"], b"version one", "device {d}");
        assert!(history_holds(&w, d, b"version two, longer"), "device {d}");
    }
    // The restored version left history; the replaced one is listed.
    let h = w.engine(1).history(Some("x")).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].entry.size, b"version two, longer".len() as u64);
    assert_clean(&w);
}

#[test]
fn rule_2_restore_brings_a_deleted_file_back() {
    let mut w = world(2);
    w.write(0, "dir/x", b"keep me");
    settle(&mut w);
    w.devices[0].fs.user_delete("dir/x");
    settle(&mut w);
    let id = w.engine(1).history(Some("dir/x")).unwrap()[0].id;
    assert_eq!(w.app_call(1, |e, now| e.restore_over(id, now)), Some(true));
    settle(&mut w);
    for d in 0..2 {
        assert_eq!(files(&w, d)["dir/x"], b"keep me", "device {d}");
    }
    assert_clean(&w);
}

/// A change the scanner has not seen yet: the call refuses and moves
/// nothing, so the unseen edit cannot be filed under the wrong version.
#[test]
fn app_calls_refuse_when_the_disk_changed() {
    let mut w = conflict_world();
    w.write(0, "y", b"y, first");
    settle(&mut w);
    w.advance(1_000_000_000);
    w.write(0, "y", b"y, second");
    settle(&mut w);
    w.advance(1_000_000_000);
    w.write(1, COPY, b"edited again, not scanned yet");
    w.write(1, "dir/x.txt", b"also edited, not scanned yet");
    w.write(1, "y", b"y, edited, not scanned yet");
    let before = w.devices[1].fs.all_files();
    for keep in [Keep::Current, Keep::Copy, Keep::Both] {
        assert_eq!(
            w.app_call(1, |e, now| e.resolve(COPY, keep, now)),
            Some(false)
        );
    }
    let id = w.engine(1).history(Some("y")).unwrap()[0].id;
    assert_eq!(w.app_call(1, |e, now| e.restore_over(id, now)), Some(false));
    assert_eq!(w.devices[1].fs.all_files(), before);
    settle(&mut w);
    assert_clean(&w);
}

/// Random seeds with restores and resolutions mixed in.
#[test]
fn random_seeds_with_app_calls_hold_the_invariants() {
    let params = syncmax_sim::Params {
        steps: 150,
        app_ops: true,
        ..Default::default()
    };
    for seed in 0..40 {
        let r = syncmax_sim::run_seed(seed, &params);
        assert!(r.problems.is_empty(), "seed {seed}: {:#?}", r.problems);
    }
}

use syncmax_engine::Direction::{self, ReceiveOnly, SendOnly, TwoWay};
const RECEIVE: Direction = ReceiveOnly {
    keep_deleted: false,
};
fn switch(w: &mut World, d: usize, mode: Direction) {
    assert_eq!(
        w.app_call(d, |e, now| e.set_direction(mode, now)),
        Some(true)
    );
}

#[test]
fn direction_send_skips_then_overrides_edits_and_additions() {
    let mut w = world(2);
    w.write(0, "x", b"mine");
    switch(&mut w, 0, SendOnly);
    settle(&mut w);
    w.write(1, "x", b"theirs");
    w.write(1, "y", b"extra");
    settle(&mut w);
    assert_eq!(files(&w, 0)["x"], b"mine");
    assert_eq!(w.engine(0).status().unwrap().not_applied, 2);
    w.restart(0);
    assert_eq!(w.engine(0).direction(), SendOnly);
    assert_eq!(w.app_call(0, |e, t| e.push_mine(t)), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 0), files(&w, 1));
    assert!(history_holds(&w, 1, b"theirs") && history_holds(&w, 1, b"extra"));
    w.write(1, "z", b"new");
    settle(&mut w);
    assert!(!files(&w, 0).contains_key("z"));
    switch(&mut w, 0, TwoWay);
    settle(&mut w);
    assert_clean(&w);
}

#[test]
fn direction_receive_undo_edits_deletes_and_additions() {
    let mut w = world(2);
    switch(&mut w, 1, RECEIVE);
    w.write(0, "x", b"original");
    w.write(0, "y", b"another");
    settle(&mut w);
    w.write(1, "x", b"local");
    w.write(1, "z", b"extra");
    w.devices[1].fs.user_delete("y");
    settle(&mut w);
    assert_eq!(files(&w, 0)["x"], b"original");
    assert_eq!(w.engine(1).status().unwrap().not_sent, 3);
    w.restart(1);
    assert_eq!(w.app_call(1, |e, t| e.undo_local(t)), Some(true));
    settle(&mut w);
    assert_eq!(files(&w, 1), files(&w, 0));
    assert!(history_holds(&w, 1, b"local") && history_holds(&w, 1, b"extra"));
    assert_eq!(w.engine(1).status().unwrap().not_sent, 0);
    assert_clean(&w);
}

#[test]
fn direction_receive_keeps_private_edit_in_history_then_releases_new_edits() {
    let mut w = world(2);
    switch(&mut w, 1, RECEIVE);
    w.write(0, "x", b"old");
    settle(&mut w);
    w.write(1, "x", b"secret");
    settle(&mut w);
    w.write(0, "x", b"replacement");
    settle(&mut w);
    assert!(history_holds(&w, 1, b"secret"));
    assert_eq!(files(&w, 1)["x"], b"replacement");
    w.write(1, "x", b"release");
    settle(&mut w);
    assert_eq!(files(&w, 0)["x"], b"replacement");
    switch(&mut w, 1, TwoWay);
    settle(&mut w);
    assert_eq!(files(&w, 0)["x"], b"release");
    assert_clean(&w);
}

#[test]
fn direction_backup_survives_delete_and_can_follow_a_recreation() {
    let mut w = world(2);
    switch(&mut w, 1, ReceiveOnly { keep_deleted: true });
    w.write(0, "photo", b"keep");
    settle(&mut w);
    w.devices[0].fs.user_delete("photo");
    settle(&mut w);
    assert_eq!(files(&w, 1)["photo"], b"keep");
    assert!(files(&w, 0).is_empty());
    w.write(0, "photo", b"retake");
    settle(&mut w);
    assert!(history_holds(&w, 1, b"keep"));
    w.devices[0].fs.user_delete("photo");
    settle(&mut w);
    switch(&mut w, 1, RECEIVE);
    settle(&mut w);
    assert!(files(&w, 1).is_empty());
    assert!(history_holds(&w, 1, b"retake"));
    assert_clean(&w);
}

#[test]
fn direction_switch_cancels_a_download_before_placement() {
    let mut w = world(2);
    w.write(0, "x", &noise(2, 300_000));
    w.scan(0);
    w.set_link(0, 1, true);
    while w.deliver(1, 0) {}
    w.poll(0);
    while w.deliver(0, 1) {}
    w.poll(1);
    assert_eq!(w.engine(1).status().unwrap().in_flight, 1);
    switch(&mut w, 1, SendOnly);
    settle(&mut w);
    assert!(files(&w, 1).is_empty());
    assert_eq!(w.engine(1).status().unwrap().not_applied, 1);
    switch(&mut w, 1, TwoWay);
    settle(&mut w);
    assert_clean(&w);
}

#[test]
fn direction_local_history_restore_stays_private_even_after_reconnect() {
    let mut w = world(2);
    w.write(0, "x", b"one");
    settle(&mut w);
    switch(&mut w, 1, RECEIVE);
    w.write(0, "x", b"replacement");
    settle(&mut w);
    let id = w.engine(1).history(None).unwrap()[0].id;
    assert_eq!(w.app_call(1, |e, t| e.restore_over(id, t)), Some(true));
    w.restart(1);
    settle(&mut w);
    assert_eq!(files(&w, 1)["x"], b"one");
    assert_eq!(files(&w, 0)["x"], b"replacement");
    assert_eq!(w.engine(1).status().unwrap().not_sent, 1);
    w.app_call(1, |e, t| e.undo_local(t));
    settle(&mut w);
    assert_clean(&w);
}

#[test]
fn direction_bulk_backup_deletes_do_not_block_later_additions() {
    let mut w = world(2);
    switch(&mut w, 1, ReceiveOnly { keep_deleted: true });
    for i in 0..520 {
        w.write(0, &format!("p{i}"), b"data");
    }
    settle(&mut w);
    for i in 0..520 {
        w.devices[0].fs.user_delete(&format!("p{i}"));
    }
    w.scan(0);
    w.write(0, "next", b"next");
    settle(&mut w);
    assert_eq!(files(&w, 1).len(), 521);
    assert_eq!(w.engine(1).status().unwrap().not_applied, 520);
    switch(&mut w, 1, TwoWay);
    w.poll(1);
    assert_eq!(w.engine(1).status().unwrap().guard_waiting, Some(520));
    assert!(w.settle(true));
    assert_clean(&w);
}

#[test]
fn direction_kept_delete_does_not_prevent_undo_of_private_edit() {
    let mut w = world(2);
    switch(&mut w, 1, ReceiveOnly { keep_deleted: true });
    w.write(0, "photo", b"shared");
    settle(&mut w);
    w.write(1, "photo", b"edited here");
    w.devices[0].fs.user_delete("photo");
    settle(&mut w);
    assert_eq!(files(&w, 1)["photo"], b"edited here");
    assert_eq!(w.app_call(1, |e, t| e.undo_local(t)), Some(true));
    settle(&mut w);
    assert!(history_holds(&w, 1, b"edited here"));
    assert_eq!(w.engine(1).status().unwrap().not_sent, 0);
}
