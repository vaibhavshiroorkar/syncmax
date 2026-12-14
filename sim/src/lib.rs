//! Deterministic simulator for the sync engine (ARCHITECTURE, Testing).
//!
//! One seed drives everything: user edits, scans, message delivery order,
//! partitions, crashes, corrupted chunks, clock skew and unplugged folders.
//! After a random phase the world settles and [`check::all`] runs the
//! invariants. The same seed always replays the same run.

pub mod check;
mod links;
pub mod world;

use rand::Rng;
pub use world::{Stats, World};

#[derive(Debug, Clone)]
pub struct Params {
    pub devices: usize,
    pub steps: usize,
    pub crashes: bool,
    pub corrupt_rate: f64,
    pub unplug: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            devices: 3,
            steps: 300,
            crashes: true,
            corrupt_rate: 0.02,
            unplug: true,
        }
    }
}

#[derive(Debug)]
pub struct Report {
    pub seed: u64,
    pub stats: Stats,
    pub settled: bool,
    pub problems: Vec<String>,
}

const PATHS: [&str; 8] = [
    "a.txt",
    "b.bin",
    "c.dat",
    "dir/d.txt",
    "dir/e.bin",
    "dir/sub/f.txt",
    "g",
    "h.doc",
];

/// File contents: small random files, or medium ones stitched from shared
/// segments so that files share chunks (dedupe, renames, splices).
struct Contents {
    segments: Vec<Vec<u8>>,
}

impl Contents {
    fn new(w: &mut World) -> Self {
        let segments = (0..6)
            .map(|_| {
                let n = w.rng.random_range(20_000..60_000);
                (0..n).map(|_| w.rng.random::<u8>()).collect()
            })
            .collect();
        Self { segments }
    }

    fn make(&self, w: &mut World) -> Vec<u8> {
        if w.rng.random_bool(0.6) {
            let n = w.rng.random_range(1..12_000);
            return (0..n).map(|_| w.rng.random::<u8>()).collect();
        }
        let mut out = Vec::new();
        for _ in 0..w.rng.random_range(2..6) {
            let s = &self.segments[w.rng.random_range(0..self.segments.len())];
            out.extend_from_slice(s);
            if w.rng.random_bool(0.3) {
                let at = w.rng.random_range(0..out.len());
                let extra: Vec<u8> = (0..w.rng.random_range(1..4000))
                    .map(|_| w.rng.random::<u8>())
                    .collect();
                out.splice(at..at, extra);
            }
        }
        out
    }
}

fn user_op(w: &mut World, c: &Contents, d: usize) {
    let existing: Vec<String> = w.devices[d].fs.user_files().into_keys().collect();
    let pick_existing = !existing.is_empty() && w.rng.random_bool(0.5);
    match w.rng.random_range(0..10) {
        0..6 => {
            let path = if pick_existing {
                existing[w.rng.random_range(0..existing.len())].clone()
            } else {
                PATHS[w.rng.random_range(0..PATHS.len())].to_string()
            };
            let data = c.make(w);
            w.write(d, &path, &data);
        }
        6..8 if !existing.is_empty() => {
            let path = &existing[w.rng.random_range(0..existing.len())];
            w.devices[d].fs.user_delete(path);
        }
        _ if !existing.is_empty() => {
            let from = existing[w.rng.random_range(0..existing.len())].clone();
            let to = PATHS[w.rng.random_range(0..PATHS.len())];
            w.devices[d].fs.user_rename(&from, to);
        }
        _ => {}
    }
}

fn random_step(w: &mut World, c: &Contents, p: &Params) {
    let n = w.devices.len();
    let d = w.rng.random_range(0..n);
    let step = w.rng.random_range(0..10_000);
    let jump = w.rng.random_range(1..2_000_000_000);
    w.advance(jump);
    match step {
        0..3500 => {
            if !w.devices[d].fs.is_unplugged() {
                user_op(w, c, d);
            }
        }
        3500..5000 => w.scan(d),
        5000..6500 => w.poll(d),
        6500..9200 => {
            let e = (d + w.rng.random_range(1..n)) % n;
            for _ in 0..w.rng.random_range(1..8) {
                w.deliver(d, e);
            }
        }
        9200..9700 => {
            let e = (d + w.rng.random_range(1..n)) % n;
            let up = !w.link_up(d, e);
            w.set_link(d, e, up);
        }
        9700..9900 if p.crashes => {
            let after = w.rng.random_range(1..40);
            w.devices[d].fs.arm_crash(after);
        }
        9900.. if p.unplug => {
            let now = w.devices[d].fs.is_unplugged();
            w.devices[d].fs.set_unplugged(!now);
        }
        _ => {}
    }
}

/// Run one seed to the end and check the invariants.
pub fn run_seed(seed: u64, p: &Params) -> Report {
    let (w, settled) = run_seed_world(seed, p);
    let mut problems = check::all(&w);
    if !settled {
        let n = w.devices.len();
        let links: Vec<String> = (0..n)
            .flat_map(|i| (i + 1..n).map(move |j| (i, j)))
            .map(|(i, j)| format!("{i}-{j} up={}", w.link_up(i, j)))
            .collect();
        problems.insert(
            0,
            format!(
                "world did not settle; links {links:?}; mismatched {:?}",
                w.link_mismatches()
            ),
        );
    }
    Report {
        seed,
        stats: w.stats.clone(),
        settled,
        problems,
    }
}

/// Run one seed's random phase and settle; returns the world for a replay
/// to inspect, and whether it settled.
pub fn run_seed_world(seed: u64, p: &Params) -> (World, bool) {
    let mut w = World::new(seed, p.devices);
    w.corrupt_rate = p.corrupt_rate;
    let c = Contents::new(&mut w);
    for step in 0..p.steps {
        random_step(&mut w, &c, p);
        let bad = w.link_mismatches();
        assert!(
            bad.is_empty(),
            "seed {seed} step {step}: links {bad:?} up but engines disagree"
        );
    }
    // Faults stop before settling: crashes armed but not fired are disarmed.
    for d in 0..w.devices.len() {
        w.devices[d].fs.disarm_crash();
    }
    w.corrupt_rate = 0.0;
    let settled = w.settle(true);
    (w, settled)
}
