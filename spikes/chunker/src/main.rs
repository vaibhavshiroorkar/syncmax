//! Spike M1 (b) runner.
//!
//! Usage: chunker-spike <dataset dir> <output prefix> <run date> <machine>
//! The dataset is the bench's (lab/syncbench/tree.py, DatasetSpec defaults).
//! Writes <prefix>.json and <prefix>.md.

mod bench;
mod edit_cost;
mod report;

use std::path::{Path, PathBuf};
use std::process::{Command, exit};
use std::{env, fs};

use bench::{Dataset, fixed_baseline, hash_only, measure_size};
use chunker_spike::KIB;
use report::{Run, markdown};

const AVG_SIZES: [usize; 3] = [16 * KIB, 32 * KIB, 64 * KIB];
const BIG_FILE: &str = "big/video.bin";

fn files_under(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            found.extend(files_under(&path)?);
        } else {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

fn load(root: &Path) -> std::io::Result<Dataset> {
    let big_path = root.join(BIG_FILE);
    let mut small = Vec::new();
    for path in files_under(root)? {
        if path != big_path {
            small.push(fs::read(&path)?);
        }
    }
    Ok(Dataset {
        small,
        big: fs::read(&big_path)?,
    })
}

/// Short commit hash, with "+dirty" if the spike's own sources have changes.
fn commit() -> String {
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .output()
            .expect("git must be on PATH");
        assert!(out.status.success(), "git {args:?} failed");
        String::from_utf8(out.stdout)
            .expect("git prints UTF-8")
            .trim()
            .to_string()
    };
    let hash = git(&["rev-parse", "--short", "HEAD"]);
    let dirty = !git(&["status", "--porcelain", "--", env!("CARGO_MANIFEST_DIR")]).is_empty();
    if dirty { format!("{hash}+dirty") } else { hash }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() != 5 {
        eprintln!("usage: chunker-spike <dataset dir> <output prefix> <run date> <machine>");
        exit(2);
    }
    let (root, prefix) = (Path::new(&args[1]), &args[2]);
    let ds = load(root).unwrap_or_else(|e| panic!("cannot read dataset {}: {e}", root.display()));
    eprintln!(
        "loaded {} small files and a {} byte big file",
        ds.small.len(),
        ds.big.len()
    );

    let key = blake3::derive_key("syncmax spike M1b chunk key", b"seed 42");
    let sizes = AVG_SIZES
        .iter()
        .map(|&avg| {
            eprintln!("measuring avg {} KiB", avg / KIB);
            measure_size(&ds, avg, &key)
        })
        .collect();
    let run = Run {
        date: args[3].clone(),
        commit: commit(),
        machine: args[4].clone(),
        dataset: format!(
            "lab/syncbench/tree.py DatasetSpec defaults, seed 42: {} small files of 1 to 32 KiB in 20 folders, one {} MiB file",
            ds.small.len(),
            ds.big.len() / (1024 * 1024)
        ),
        threads: 1,
        reps: bench::REPS,
        hash_only: hash_only(&ds, &key),
        sizes,
        fixed_128k: fixed_baseline(&ds.big, &key),
    };
    let json = serde_json::to_string_pretty(&run).expect("run serializes");
    fs::write(format!("{prefix}.json"), json + "\n").expect("write JSON");
    fs::write(format!("{prefix}.md"), markdown(&run)).expect("write Markdown");
    eprintln!("wrote {prefix}.json and {prefix}.md");
}
