//! The cloud peer in the simulator (M3 plan, "How success is measured").
//! The GC tests were written before the GC code (step 5), as the repo rule
//! asks for any change near the never-lose-data rules, and passed once GC
//! existed (step 6). `gc_with_no_grace_loses_a_chunk` shows the checker
//! catches the loss D18's grace period prevents.

use syncmax_sim::cloud::sim_timing;
use syncmax_sim::{CloudMode, Params, World, run_seed};

const HOUR: i64 = 3_600_000_000_000;

fn seeds(mode: CloudMode, range: std::ops::Range<u64>) {
    let p = Params {
        cloud: mode,
        gc_devices: 2,
        ..Params::default()
    };
    for seed in range {
        let r = run_seed(seed, &p);
        assert!(r.problems.is_empty(), "seed {seed}: {:#?}", r.problems);
    }
}

#[test]
fn devices_never_online_together_converge_with_store_faults() {
    seeds(CloudMode::Alone, 0..12);
}

#[test]
fn devices_with_links_and_a_cloud_converge() {
    seeds(CloudMode::Mixed, 0..8);
}

/// A file stitched from repeated blocks, so it spans several chunks.
fn content(tag: u8, kb: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(kb * 1024);
    let mut x = 0x9e37_79b9_7f4a_7c15u64 ^ u64::from(tag);
    for _ in 0..kb * 1024 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push((x >> 24) as u8);
    }
    out
}

fn world(gc: &[bool], grace: i64) -> World {
    let mut t = sim_timing();
    t.grace = grace;
    World::with_cloud(7, gc.len(), gc, t)
}

fn packs(w: &World) -> usize {
    w.cloud()
        .store
        .snapshot()
        .keys()
        .filter(|p| p.contains("/packs/"))
        .count()
}

/// A GC run on `d`: the lease, the wait, the run.
fn gc_run(w: &mut World, d: usize) {
    w.advance(sim_timing().gc_every);
    w.cloud_work(d);
    w.advance(sim_timing().lease_wait + 1);
    w.cloud_work(d);
}

#[test]
fn gc_frees_garbage() {
    let mut w = world(&[true, false], sim_timing().grace);
    w.write(0, "x.bin", &content(1, 300));
    w.cloud_session(0);
    let full = packs(&w);
    assert!(full > 0);
    w.devices[0].fs.user_delete("x.bin");
    w.cloud_session(0);
    w.cloud_session(1);
    gc_run(&mut w, 0);
    assert_eq!(packs(&w), full, "condemned, not deleted, within the grace");
    w.advance(sim_timing().grace);
    gc_run(&mut w, 0);
    assert_eq!(packs(&w), 0, "garbage gone after the grace");
    assert!(w.check_store().is_empty(), "{:?}", w.check_store());
}

/// d1 plans an upload that reuses chunks of a pack nobody references,
/// and commits after d0's GC ran. D18 keeps the pack; with no grace the
/// same race loses the chunks, and I6 catches it.
fn race(grace: i64) -> World {
    let mut w = world(&[true, false], grace);
    let a = content(2, 300);
    w.write(0, "x.bin", &a);
    w.cloud_session(0);
    w.devices[0].fs.user_delete("x.bin");
    w.cloud_session(0);
    w.cloud_session(1);
    // d1 writes the same bytes plus a new tail, gets as far as planning.
    let mut b = a.clone();
    b.extend_from_slice(&content(3, 64));
    w.write(1, "y.bin", &b);
    w.set_cloud_link(1, true);
    w.scan(1);
    w.cloud_deliver(1, 1000); // hellos
    w.poll(1); // the engine announces y.bin
    w.cloud_deliver(1, 1000);
    w.cloud_work(1); // plan: reuse x.bin's chunks, ask for the new tail
    w.cloud_deliver(1, 1000);
    w.cloud_deliver(1, 1000);
    assert!(w.cloud().devs[1].peer.status().uploading);
    // d0 collects garbage meanwhile.
    gc_run(&mut w, 0);
    // d1 commits, well inside its window.
    w.cloud_work(1);
    assert!(!w.cloud().devs[1].peer.status().uploading, "committed");
    w.set_cloud_link(1, false);
    w
}

#[test]
fn gc_keeps_a_chunk_a_writer_reuses() {
    let mut w = race(sim_timing().grace);
    assert!(w.check_store().is_empty(), "{:?}", w.check_store());
    w.advance(sim_timing().grace + HOUR);
    gc_run(&mut w, 0);
    assert!(w.check_store().is_empty(), "{:?}", w.check_store());
    w.cloud_session(0);
    let got = w.devices[0].fs.user_files() == w.devices[1].fs.user_files();
    assert!(got, "d0 gets y.bin, chunks and all");
}

#[test]
fn gc_with_no_grace_loses_a_chunk() {
    let mut w = race(0);
    let problems = w.check_store();
    assert!(
        problems.iter().any(|p| p.starts_with("I6")),
        "the checker must catch the lost chunk: {problems:?}"
    );
}

/// The engine answers "missing" for a chunk it cannot read, here because
/// the disk is unplugged. The entry must wait and go up later, not be
/// skipped for good (found by seed 58 of `--cloud alone --gc 2`).
#[test]
fn an_entry_the_engine_could_not_read_goes_up_later() {
    let mut w = world(&[false, false], sim_timing().grace);
    w.write(0, "u.bin", &content(5, 100));
    w.scan(0);
    w.devices[0].fs.set_unplugged(true);
    w.cloud_burst(0, 3);
    w.set_cloud_link(0, false);
    w.devices[0].fs.set_unplugged(false);
    w.cloud_session(0);
    w.cloud_session(1);
    let got = w.devices[1].fs.user_files() == w.devices[0].fs.user_files();
    assert!(got, "d1 gets u.bin");
}

/// GC deletes a pack, and a stale list still shows it. Its condemnation
/// must stay on record while lists can show the pack, or a writer reuses
/// chunks that are gone (W1). Found by seed 768 of `--cloud alone --gc 2
/// --steps 1000`.
#[test]
fn a_deleted_pack_stays_condemned_while_lists_can_show_it() {
    let mut w = world(&[true, false], sim_timing().grace);
    let a = content(6, 300);
    w.write(0, "x.bin", &a);
    w.cloud_session(0);
    w.cloud_session(1);
    w.devices[0].fs.user_delete("x.bin");
    w.cloud_session(0);
    w.cloud_session(1);
    gc_run(&mut w, 0);
    w.advance(sim_timing().grace);
    // Every list now shows deleted objects for up to S.
    w.cloud().store.set_faults(syncmax_store::Faults {
        stale_ns: sim_timing().staleness,
        stale_rate: 1.0,
        ..Default::default()
    });
    gc_run(&mut w, 0);
    assert_eq!(packs(&w), 0, "the garbage pack is deleted");
    // d1 writes the same bytes; its list still shows the deleted pack.
    w.write(1, "y.bin", &a);
    w.cloud_session(1);
    assert!(w.check_store().is_empty(), "{:?}", w.check_store());
}

/// A crash at any store call while an upload leaves an entry out (its
/// disk unplugged) must not lose that entry.
#[test]
fn a_crash_while_an_entry_waits_loses_nothing() {
    for seed in 0..4 {
        for k in 1..30 {
            let mut w = World::with_cloud(seed, 2, &[false, false], sim_timing());
            w.write(0, "x.txt", b"soon deleted");
            w.cloud_session(0);
            w.devices[0].fs.user_delete("x.txt");
            w.write(0, "y.bin", &content(7, 40));
            w.scan(0);
            w.devices[0].fs.set_unplugged(true);
            w.cloud().store.handle(0).arm_crash(k);
            w.cloud_burst(0, 3);
            w.set_cloud_link(0, false);
            w.cloud().store.handle(0).disarm_crash();
            // Offline, the restarted peer reads the store first: a segment
            // that landed before the crash moves its batch counter on.
            w.cloud_work(0);
            w.devices[0].fs.set_unplugged(false);
            w.cloud_session(0);
            w.cloud_session(1);
            let same = w.devices[1].fs.user_files() == w.devices[0].fs.user_files();
            assert!(same, "seed {seed}, crash at call {k}: d1 differs");
            assert!(w.check_store().is_empty(), "{:?}", w.check_store());
        }
    }
}

/// Long random runs that once failed, at the parameters that found them:
/// a waiting entry noted only after its segment was written, lost when
/// the segment landed just before a crash and the restarted peer read
/// the store before reconnecting. They replay exactly only while the
/// simulator's random stream is unchanged.
#[test]
fn long_seeds_that_once_failed() {
    let p = Params {
        cloud: CloudMode::Alone,
        gc_devices: 2,
        steps: 1000,
        ..Params::default()
    };
    for seed in [28, 156, 1333, 1917, 2474, 2672, 2838] {
        let r = run_seed(seed, &p);
        assert!(r.problems.is_empty(), "seed {seed}: {:#?}", r.problems);
    }
}

/// Log compaction: snapshots replace old segments once lists have had S
/// to show them, and a device that never read the log starts from the
/// snapshot and converges (M3 step 7, D18 C1).
#[test]
fn compaction_keeps_the_log_readable() {
    let mut w = world(&[false, false], sim_timing().grace);
    for i in 0..10u8 {
        w.write(0, &format!("f{i}.txt"), &content(20 + i, 2));
        w.cloud_session(0);
    }
    let logs = |w: &World, ext: &str| {
        w.cloud()
            .store
            .snapshot()
            .keys()
            .filter(|p| p.ends_with(ext))
            .count()
    };
    assert!(logs(&w, ".snap") >= 1, "snapshots written");
    assert!(w.check_store().is_empty(), "{:?}", w.check_store());
    let before = logs(&w, ".seg");
    w.advance(sim_timing().staleness + HOUR);
    w.cloud_session(0);
    assert!(logs(&w, ".seg") < before, "covered segments deleted");
    assert!(w.check_store().is_empty(), "{:?}", w.check_store());
    w.cloud_session(1);
    let same = w.devices[1].fs.user_files() == w.devices[0].fs.user_files();
    assert!(same, "d1 starts from the snapshot and converges");
}

/// A device that only received files from the cloud still tells its cloud
/// peer how far its index got, so the peer's committed point (and its
/// next hello) catches up. Before, the engine skipped versions that came
/// from that peer and sent no batch, and the daemon's status never showed
/// the device as fully uploaded (M3 step 8 end-to-end test).
#[test]
fn a_device_that_only_received_reports_its_progress() {
    let mut w = world(&[false, false], sim_timing().grace);
    w.write(0, "a.txt", &content(4, 3));
    w.cloud_session(0);
    w.cloud_session(1);
    assert_eq!(w.devices[1].fs.user_files(), w.devices[0].fs.user_files());
    let seq = w.engine(1).status().unwrap().local_seq;
    assert!(seq > 0);
    let st = w.cloud().devs[1].peer.status();
    assert_eq!(st.committed_upto, seq, "{st:?}");
}

#[test]
fn direction_cloud_never_publishes_private_edits() {
    use syncmax_engine::Direction::*;
    let mut w = world(&[false, false], HOUR);
    w.app_call(1, |e, t| {
        e.set_direction(
            ReceiveOnly {
                keep_deleted: false,
            },
            t,
        )
    });
    w.app_call(0, |e, t| e.set_direction(SendOnly, t));
    w.write(0, "photo", b"original");
    w.write(1, "private", b"secret");
    assert!(w.settle(false));
    assert_eq!(w.devices[1].fs.user_files()["photo"], b"original");
    assert_eq!(w.engine(0).status().unwrap().not_applied, 0);
    w.app_call(0, |e, t| e.set_direction(TwoWay, t));
    assert!(w.settle(false));
    assert!(!w.devices[0].fs.user_files().contains_key("private"));
    w.app_call(1, |e, t| e.set_direction(TwoWay, t));
    assert!(w.settle(false));
    assert_eq!(w.devices[0].fs.user_files()["private"], b"secret");
}

#[test]
fn ignore_cloud_never_carries_ignored_paths_until_they_stop_being_ignored() {
    use syncmax_engine::IgnoreSettings;
    let set = |w: &mut World, d: usize, patterns: &[&str]| {
        let s = IgnoreSettings {
            patterns: patterns.iter().map(|p| p.to_string()).collect(),
            defaults: false,
        };
        assert_eq!(w.set_ignores(d, s), Some(true));
    };
    let mut w = world(&[false, false], HOUR);
    set(&mut w, 0, &["*.tmp"]);
    w.write(0, "scratch.tmp", b"stays on d0");
    w.write(0, "notes", b"shared");
    w.write(1, "theirs.tmp", b"stays on d1 for now");
    assert!(w.settle(false));
    assert!(
        w.engine(1)
            .index()
            .get_file("scratch.tmp")
            .unwrap()
            .is_none()
    );
    assert_eq!(w.devices[1].fs.user_files()["notes"], b"shared");
    assert!(!w.devices[0].fs.user_files().contains_key("theirs.tmp"));
    assert!(syncmax_sim::check::never_destroy(&w).is_empty());
    set(&mut w, 0, &[]);
    assert!(w.settle(false));
    assert_eq!(w.devices[0].fs.user_files(), w.devices[1].fs.user_files());
    assert_eq!(w.devices[0].fs.user_files().len(), 3);
}

#[test]
fn ignore_changes_with_a_cloud_converge() {
    for (mode, range) in [(CloudMode::Alone, 0..6), (CloudMode::Mixed, 0..6)] {
        let p = Params {
            cloud: mode,
            gc_devices: 2,
            ignore_ops: true,
            ..Params::default()
        };
        for seed in range {
            let r = run_seed(seed, &p);
            assert!(
                r.problems.is_empty(),
                "{mode:?} seed {seed}: {:#?}",
                r.problems
            );
        }
    }
}
