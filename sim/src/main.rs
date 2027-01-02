//! Run many simulator seeds in parallel and report any broken invariant.
//!
//! `cargo run --release -p syncmax-sim -- [--seeds N] [--start S] [--threads T] [--steps K]`
//! `[--cloud alone|mixed] [--gc G]`: sync through a faulty in-memory store,
//! with GC running on the first G devices. `--app-ops`: users also restore
//! kept versions and resolve conflicts, as from the app. `--direction-ops`
//! adds mode switches, Undo and Make the others match. All devices
//! return to two-way before the final convergence check. `--ignore-ops`
//! changes ignore patterns; all devices stop ignoring before that check.
//! `--remove-ops` deletes files from the app, removes them from one device
//! only and brings them back; all come back before that check.
//! `--move-ops` renames and moves files and folders from the app.
//! `--dir-ops` makes, empties and deletes folders as a file manager does.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use syncmax_sim::{CloudMode, Params, run_seed};

fn arg(args: &[String], name: &str, default: u64) -> u64 {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(|v| {
            v.parse()
                .unwrap_or_else(|_| panic!("{name} needs a number"))
        })
        .unwrap_or(default)
}

fn cloud_mode(args: &[String]) -> CloudMode {
    let Some(i) = args.iter().position(|a| a == "--cloud") else {
        return CloudMode::Off;
    };
    match args.get(i + 1).map(String::as_str) {
        Some("alone") => CloudMode::Alone,
        Some("mixed") => CloudMode::Mixed,
        other => panic!("--cloud needs alone or mixed, got {other:?}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seeds = arg(&args, "--seeds", 1000);
    let start = arg(&args, "--start", 0);
    let threads = arg(
        &args,
        "--threads",
        std::thread::available_parallelism().map_or(4, |n| n.get() as u64),
    );
    let params = Params {
        steps: arg(&args, "--steps", Params::default().steps as u64) as usize,
        devices: arg(&args, "--devices", Params::default().devices as u64) as usize,
        cloud: cloud_mode(&args),
        gc_devices: arg(&args, "--gc", 0) as usize,
        direction_ops: args.iter().any(|a| a == "--direction-ops"),
        app_ops: args.iter().any(|a| a == "--app-ops"),
        ignore_ops: args.iter().any(|a| a == "--ignore-ops"),
        remove_ops: args.iter().any(|a| a == "--remove-ops"),
        move_ops: args.iter().any(|a| a == "--move-ops"),
        dir_ops: args.iter().any(|a| a == "--dir-ops"),
        ..Params::default()
    };
    let next = Arc::new(AtomicU64::new(start));
    let failures = Arc::new(Mutex::new(Vec::new()));
    let totals = Arc::new(Mutex::new((
        0u64,
        0u64,
        0u64,
        0u64,
        0u64,
        (0u64, 0u64, 0u64),
    )));
    let began = Instant::now();
    let workers: Vec<_> = (0..threads)
        .map(|_| {
            let (next, failures, totals, params) = (
                next.clone(),
                failures.clone(),
                totals.clone(),
                params.clone(),
            );
            std::thread::spawn(move || {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= start + seeds {
                        break;
                    }
                    let r = std::panic::catch_unwind(|| run_seed(seed, &params));
                    match r {
                        Ok(r) => {
                            let mut t = totals.lock().unwrap();
                            t.0 += 1;
                            t.1 += r.stats.crashes;
                            t.2 += r.stats.corruptions;
                            t.3 += r.stats.packs_deleted;
                            t.4 += r.stats.snapshots;
                            t.5.0 += r.stats.app_done;
                            t.5.1 += r.stats.app_refused;
                            t.5.2 += r.stats.brought_back;
                            if !r.problems.is_empty() {
                                eprintln!("seed {seed}: {}", r.problems.join("; "));
                                failures.lock().unwrap().push(seed);
                            }
                        }
                        Err(_) => {
                            eprintln!("seed {seed}: panicked");
                            failures.lock().unwrap().push(seed);
                        }
                    }
                }
            })
        })
        .collect();
    for w in workers {
        w.join().expect("worker");
    }
    let secs = began.elapsed().as_secs_f64();
    let (runs, crashes, corruptions, gc_deleted, snapshots, (app_done, app_refused, back)) =
        *totals.lock().unwrap();
    let failures = failures.lock().unwrap();
    println!(
        "seeds {start}..{}: {runs} ran, {} failed, {crashes} crashes and {corruptions} corrupted chunks injected, {gc_deleted} packs deleted by GC, {snapshots} log snapshots, {secs:.1} s ({:.0} seeds/s, {threads} threads)",
        start + seeds,
        failures.len(),
        runs as f64 / secs
    );
    if params.app_ops
        || params.direction_ops
        || params.ignore_ops
        || params.remove_ops
        || params.move_ops
    {
        println!("app actions: {app_done} ran, {app_refused} refused, {back} files brought back");
    }
    if !failures.is_empty() {
        let mut f = failures.clone();
        f.sort_unstable();
        println!("failed seeds: {f:?}");
        std::process::exit(1);
    }
}
