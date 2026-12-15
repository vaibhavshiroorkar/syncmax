//! M3 step 5: the cloud peer in the simulator (plan, "How success is
//! measured"). Written before the GC code, as the repo rule asks for any
//! change near the never-lose-data rules: `gc_frees_garbage` and
//! `gc_with_no_grace_loses_a_chunk` fail until GC exists (M3 step 6).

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
#[ignore = "GC arrives in M3 step 6"]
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
#[ignore = "GC arrives in M3 step 6"]
fn gc_with_no_grace_loses_a_chunk() {
    let mut w = race(0);
    let problems = w.check_store();
    assert!(
        problems.iter().any(|p| p.starts_with("I6")),
        "the checker must catch the lost chunk: {problems:?}"
    );
}
