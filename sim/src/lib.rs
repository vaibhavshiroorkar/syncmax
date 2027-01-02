//! Deterministic simulator for the sync engine (ARCHITECTURE, Testing).
//!
//! One seed drives everything: user edits, scans, message delivery order,
//! partitions, crashes, corrupted chunks, clock skew and unplugged folders.
//! After a random phase the world settles and [`check::all`] runs the
//! invariants. The same seed always replays the same run.

pub mod check;
mod check_cloud;
pub mod cloud;
mod links;
pub mod world;

use rand::Rng;
use syncmax_engine::Keep;
pub use world::{Stats, World};

/// Whether and how devices use a cloud store (M3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudMode {
    /// Direct links only, as in M2.
    Off,
    /// Cloud only, one device online at a time: never online together.
    Alone,
    /// Direct links and the cloud at once.
    Mixed,
}

#[derive(Debug, Clone)]
pub struct Params {
    pub devices: usize,
    pub steps: usize,
    pub crashes: bool,
    pub corrupt_rate: f64,
    pub unplug: bool,
    pub cloud: CloudMode,
    /// How many devices run GC (the first ones).
    pub gc_devices: usize,
    /// Lost writes, stale lists and transient errors in the store.
    pub store_faults: bool,
    /// Users also restore kept versions and resolve conflicts from the app.
    /// Off by default: it draws from the random generator, so recorded
    /// seeds would replay differently.
    pub app_ops: bool,
    /// Switch directions and use both agreement actions during faults.
    pub direction_ops: bool,
    /// Change ignore patterns now and then (D28). Users also write files
    /// that only ignore runs use, so recorded seeds replay as before.
    pub ignore_ops: bool,
    /// Delete files from the app, remove them from one device only and
    /// bring them back (D47).
    pub remove_ops: bool,
    /// Rename and move files and directories from the app, and make new
    /// directories (D52).
    pub move_ops: bool,
    /// Users make, empty and delete directories in a file manager (D57).
    pub dir_ops: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            devices: 3,
            steps: 300,
            crashes: true,
            corrupt_rate: 0.02,
            unplug: true,
            cloud: CloudMode::Off,
            gc_devices: 0,
            store_faults: true,
            app_ops: false,
            direction_ops: false,
            ignore_ops: false,
            remove_ops: false,
            move_ops: false,
            dir_ops: false,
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

/// [`PATHS`] plus names the ignore runs' patterns and defaults pick out.
const IGNORE_PATHS: [&str; 11] = [
    "a.txt",
    "b.bin",
    "c.dat",
    "dir/d.txt",
    "dir/e.bin",
    "dir/sub/f.txt",
    "g",
    "h.doc",
    "Thumbs.db",
    "dir/sub/x.tmp",
    "dir/.DS_Store",
];

/// Patterns an ignore run draws from: names, extensions, anchored and
/// directory-only patterns, and a negation.
const PATTERNS: [&str; 10] = [
    "*.bin",
    "*.tmp",
    "dir/",
    "sub",
    "/g",
    "*.txt",
    "!a.txt",
    "h.doc",
    "dir/sub/f.txt",
    "*.TXT",
];

fn paths(p: &Params) -> &'static [&'static str] {
    if p.ignore_ops { &IGNORE_PATHS } else { &PATHS }
}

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

fn user_op(w: &mut World, c: &Contents, d: usize, paths: &[&str]) {
    let existing: Vec<String> = w.devices[d].fs.user_files().into_keys().collect();
    let pick_existing = !existing.is_empty() && w.rng.random_bool(0.5);
    match w.rng.random_range(0..10) {
        0..6 => {
            let path = if pick_existing {
                existing[w.rng.random_range(0..existing.len())].clone()
            } else {
                paths[w.rng.random_range(0..paths.len())].to_string()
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
            let to = paths[w.rng.random_range(0..paths.len())];
            w.devices[d].fs.user_rename(&from, to);
        }
        _ => {}
    }
}

/// A user action from the app: resolve an open conflict one of three ways,
/// or restore a kept version over the file at its path.
fn app_op(w: &mut World, d: usize) {
    let conflicts = w.engine(d).conflicts().expect("list conflicts");
    if !conflicts.is_empty() && w.rng.random_bool(0.7) {
        let copy = conflicts[w.rng.random_range(0..conflicts.len())]
            .copy
            .path
            .clone();
        let keep = [Keep::Current, Keep::Copy, Keep::Both][w.rng.random_range(0..3)];
        w.app_call(d, |e, now| e.resolve(&copy, keep, now));
        return;
    }
    let history = w.engine(d).history(None).expect("list history");
    if !history.is_empty() {
        let id = history[w.rng.random_range(0..history.len())].id;
        w.app_call(d, |e, now| e.restore_over(id, now));
    }
}

fn direction_op(w: &mut World) {
    use syncmax_engine::Direction::*;
    let d = w.rng.random_range(0..w.devices.len());
    if w.rng.random_bool(0.35) {
        match w.engine(d).direction() {
            SendOnly => {
                w.app_call(d, |e, t| e.push_mine(t));
                return;
            }
            ReceiveOnly { .. } => {
                w.app_call(d, |e, t| e.undo_local(t));
                return;
            }
            TwoWay => {}
        }
    }
    let mode = [
        TwoWay,
        SendOnly,
        ReceiveOnly { keep_deleted: true },
        ReceiveOnly {
            keep_deleted: false,
        },
    ][w.rng.random_range(0..4)];
    w.app_call(d, |e, t| e.set_direction(mode, t));
}

/// Give one device a new random set of ignore patterns.
fn ignore_op(w: &mut World) {
    let d = w.rng.random_range(0..w.devices.len());
    let n = w.rng.random_range(0..4);
    let patterns = (0..n)
        .map(|_| PATTERNS[w.rng.random_range(0..PATTERNS.len())].to_string())
        .collect();
    let defaults = w.rng.random_bool(0.5);
    w.set_ignores(d, syncmax_engine::IgnoreSettings { patterns, defaults });
}

/// Delete a file everywhere, remove one from this device only, or bring
/// one back.
fn remove_op(w: &mut World) {
    let d = w.rng.random_range(0..w.devices.len());
    let mut here = Vec::new();
    let mut away = Vec::new();
    w.engine(d)
        .index()
        .for_each_file(|r| {
            if r.here() {
                here.push(item_path(r.entry.path));
            } else if !r.entry.deleted {
                away.push(item_path(r.entry.path));
            }
        })
        .expect("read the index");
    let roll = w.rng.random_range(0..10);
    if roll < 3 && !away.is_empty() {
        let p = vec![away[w.rng.random_range(0..away.len())].clone()];
        w.bring_back(d, &p);
    } else if !here.is_empty() {
        let p = vec![here[w.rng.random_range(0..here.len())].clone()];
        if roll < 4 {
            w.app_call(d, |e, t| e.delete(&p, t));
        } else {
            // Peers are apart most of the time, and nothing is removed
            // then: mostly meet one first, and talk for a while.
            if w.rng.random_bool(0.8) && !w.devices[d].fs.is_unplugged() {
                let e = (d + w.rng.random_range(1..w.devices.len())) % w.devices.len();
                w.set_link(d, e, true);
                let rounds = w.rng.random_range(2..8);
                for i in 0..rounds {
                    if i == rounds / 2 {
                        w.start_removal(d, &p);
                    }
                    for k in [d, e] {
                        w.poll(k);
                    }
                    if w.link_up(d, e) {
                        while w.deliver(d, e) || w.deliver(e, d) {}
                    }
                }
            } else {
                w.start_removal(d, &p);
            }
        }
    }
}

/// What the app lists for an entry: a folder is known by its own path.
fn item_path(path: String) -> String {
    syncmax_types::marked_dir(&path).map_or(path.clone(), String::from)
}

/// Names a random move gives, among them ones in use and ones that differ
/// in case only.
const MOVE_TO: [&str; 10] = [
    "a.txt",
    "dir",
    "Dir",
    "dir/sub",
    "new",
    "new/dir",
    "dir/new",
    "sub",
    "z.txt",
    "new/z.txt",
];

/// Move one or two files or directories, or make a directory.
fn move_op(w: &mut World) {
    let d = w.rng.random_range(0..w.devices.len());
    let to = MOVE_TO[w.rng.random_range(0..MOVE_TO.len())];
    if w.rng.random_bool(0.2) {
        w.make_dir(d, to);
        return;
    }
    let mut from: Vec<String> = Vec::new();
    w.engine(d)
        .index()
        .for_each_file(|r| {
            if !r.entry.deleted {
                let p = item_path(r.entry.path);
                from.extend(p.match_indices('/').map(|(i, _)| p[..i].to_string()));
                from.push(p);
            }
        })
        .expect("read the index");
    from.sort();
    from.dedup();
    if from.is_empty() {
        return;
    }
    let mut pick = || from[w.rng.random_range(0..from.len())].clone();
    let (one, two) = (pick(), pick());
    let mut items = vec![(one, to.to_string())];
    if two != items[0].0 && w.rng.random_bool(0.3) {
        items.push((two, MOVE_TO[w.rng.random_range(0..MOVE_TO.len())].into()));
    }
    // Mostly after a scan: a change it did not see yet is refused.
    if w.rng.random_bool(0.7) {
        w.scan(d);
    }
    w.move_items(d, &items);
}

/// Make a directory, delete one with all that is in it, or delete a file
/// and leave its directory, as in a file manager.
fn dir_op(w: &mut World) {
    let d = w.rng.random_range(0..w.devices.len());
    let fs = w.devices[d].fs.clone();
    if fs.is_unplugged() {
        return;
    }
    let roll = w.rng.random_range(0..10);
    let dirs: Vec<String> = fs.user_dirs().into_iter().collect();
    let files: Vec<String> = fs.user_files().into_keys().collect();
    if roll < 3 && !dirs.is_empty() {
        fs.user_remove_dir(&dirs[w.rng.random_range(0..dirs.len())]);
    } else if roll < 6 && !files.is_empty() {
        fs.user_delete_in_place(&files[w.rng.random_range(0..files.len())]);
    } else {
        fs.user_make_dir(DIRS[w.rng.random_range(0..DIRS.len())]);
    }
}

/// Directories a user makes: with files in them on another device, in one
/// another, and next to them.
const DIRS: [&str; 6] = ["dir", "dir/sub", "dir/new", "new", "new/a/b", "lone"];

fn ignore_nothing() -> syncmax_engine::IgnoreSettings {
    syncmax_engine::IgnoreSettings {
        patterns: Vec::new(),
        defaults: false,
    }
}

fn random_step(w: &mut World, c: &Contents, p: &Params) {
    let n = w.devices.len();
    let d = w.rng.random_range(0..n);
    if p.app_ops && w.rng.random_bool(0.1) {
        let jump = w.rng.random_range(1..2_000_000_000);
        w.advance(jump);
        app_op(w, d);
        return;
    }
    let step = w.rng.random_range(0..10_000);
    let jump = w.rng.random_range(1..2_000_000_000);
    w.advance(jump);
    match step {
        0..3500 => {
            if !w.devices[d].fs.is_unplugged() {
                user_op(w, c, d, paths(p));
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

const MINUTE: i64 = 60_000_000_000;
const DAY: i64 = 24 * 60 * MINUTE;

/// A random step in a cloud world. Now and then the clock jumps by up to
/// two days, so grace periods and commit windows run out mid-run.
fn cloud_random_step(w: &mut World, c: &Contents, p: &Params) {
    let n = w.devices.len();
    let d = w.rng.random_range(0..n);
    let step = w.rng.random_range(0..10_000);
    let jump = if w.rng.random_bool(0.03) {
        w.rng.random_range(MINUTE..2 * DAY)
    } else {
        w.rng.random_range(1..2_000_000_000)
    };
    w.advance(jump);
    let alone = w.cloud().alone;
    match step {
        0..3000 => {
            if !w.devices[d].fs.is_unplugged() {
                user_op(w, c, d, paths(p));
            }
        }
        3000..4000 => w.scan(d),
        4000..5000 => w.poll(d),
        5000..6200 => w.cloud_work(d),
        6200..8000 => {
            let k = w.rng.random_range(1..8);
            w.cloud_deliver(d, k);
        }
        8000..8600 => {
            let up = !w.cloud_up(d);
            if up && alone {
                for e in (0..n).filter(|&e| e != d) {
                    w.set_cloud_link(e, false);
                }
            }
            w.set_cloud_link(d, up);
        }
        8600..9100 if !alone => {
            let e = (d + w.rng.random_range(1..n)) % n;
            for _ in 0..w.rng.random_range(1..8) {
                w.deliver(d, e);
            }
        }
        9100..9300 if !alone => {
            let e = (d + w.rng.random_range(1..n)) % n;
            let up = !w.link_up(d, e);
            w.set_link(d, e, up);
        }
        9300..9500 if p.crashes => {
            let after = w.rng.random_range(1..40);
            w.devices[d].fs.arm_crash(after);
        }
        9500..9700 if p.crashes => {
            let after = w.rng.random_range(1..30);
            w.cloud().store.handle(d).arm_crash(after);
        }
        9700..9800 if p.unplug => {
            let now = w.devices[d].fs.is_unplugged();
            w.devices[d].fs.set_unplugged(!now);
        }
        9800..10_000 => {
            let rounds = w.rng.random_range(1..6);
            w.cloud_burst(d, rounds);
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
    let mut w = match p.cloud {
        CloudMode::Off => World::new(seed, p.devices),
        mode => {
            let gc: Vec<bool> = (0..p.devices).map(|d| d < p.gc_devices).collect();
            let mut w = World::with_cloud(seed, p.devices, &gc, cloud::sim_timing());
            w.cloud_mut().alone = mode == CloudMode::Alone;
            if p.store_faults {
                w.cloud().store.set_faults(cloud::sim_faults());
            }
            w
        }
    };
    w.corrupt_rate = p.corrupt_rate;
    let c = Contents::new(&mut w);
    for step in 0..p.steps {
        if (p.app_ops || p.direction_ops || p.ignore_ops || p.remove_ops || p.move_ops || p.dir_ops)
            && step == p.steps / 2
        {
            // Links are down most of the random phase, so little history
            // or conflict exists to act on. Sync once halfway; the second
            // half then restores and resolves among ongoing edits.
            w.settle(true);
        }
        if p.direction_ops && w.rng.random_bool(0.08) {
            direction_op(&mut w);
        } else if p.ignore_ops && w.rng.random_bool(0.06) {
            ignore_op(&mut w);
        } else if p.remove_ops && w.rng.random_bool(0.08) {
            remove_op(&mut w);
        } else if p.move_ops && w.rng.random_bool(0.08) {
            move_op(&mut w);
        } else if p.dir_ops && w.rng.random_bool(0.08) {
            dir_op(&mut w);
        } else if p.cloud == CloudMode::Off {
            random_step(&mut w, &c, p);
        } else {
            cloud_random_step(&mut w, &c, p);
            note_store_problems(&mut w, &format!("step {step}"));
        }
        let bad = w.link_mismatches();
        assert!(
            bad.is_empty(),
            "seed {seed} step {step}: links {bad:?} up but engines disagree"
        );
    }
    // Faults stop before settling: crashes armed but not fired are disarmed.
    for dev in &mut w.devices {
        dev.fs.disarm_crash();
    }
    if p.direction_ops {
        for d in 0..w.devices.len() {
            w.devices[d].fs.set_unplugged(false);
            assert_eq!(
                w.app_call(d, |e, t| e
                    .set_direction(syncmax_engine::Direction::TwoWay, t)),
                Some(true)
            );
        }
    }
    if p.ignore_ops {
        // Ignored files differ between devices by design. Stop ignoring
        // everywhere, so the final check also covers files that stop
        // being ignored and merge with what the others have.
        for d in 0..w.devices.len() {
            w.devices[d].fs.set_unplugged(false);
            assert_eq!(w.set_ignores(d, ignore_nothing()), Some(true));
        }
    }
    w.corrupt_rate = 0.0;
    if p.remove_ops {
        // Settle with files still away, then bring every one back: that
        // works only if some device kept each of them.
        w.settle(true);
        w.obs.away = check::never_destroy(&w);
        w.obs.away.extend(check::someone_has_it(&w));
        for d in 0..w.devices.len() {
            w.bring_back_all(d);
        }
    }
    let settled = w.settle(true);
    note_store_problems(&mut w, "after settling");
    if let Some(c) = &w.cloud {
        for d in &c.devs {
            let s = d.peer.status();
            w.stats.packs_deleted += s.packs_deleted;
            w.stats.snapshots += s.snapshots_written;
        }
    }
    (w, settled)
}

/// Keep the first store invariant failures (I6, I7) for the report.
fn note_store_problems(w: &mut World, when: &str) {
    if w.cloud.is_none() || !w.obs.store.is_empty() {
        return;
    }
    let problems = w.check_store();
    w.obs.store = problems
        .into_iter()
        .map(|p| format!("{when}: {p}"))
        .collect();
}
