//! The measurements: throughput, chunk statistics and edit costs.

use std::hint::black_box;
use std::time::Instant;

use chunker_spike::{KIB, Params, chunk_ids, cut_lengths, fixed_ids};
use serde::Serialize;

use crate::edit_cost::{EditCosts, edit_costs};

const MIB: f64 = 1024.0 * 1024.0;
pub const REPS: usize = 5;
pub const FIXED_BLOCK: usize = 128 * KIB;

pub struct Dataset {
    pub small: Vec<Vec<u8>>,
    pub big: Vec<u8>,
}

impl Dataset {
    fn small_bytes(&self) -> usize {
        self.small.iter().map(Vec::len).sum()
    }
}

#[derive(Serialize)]
pub struct Rate {
    pub median_mib_s: f64,
    pub min_mib_s: f64,
    pub max_mib_s: f64,
}

/// Runs `work` once to warm up, then REPS times; rates in MiB/s over `bytes`.
fn rate(bytes: usize, mut work: impl FnMut() -> usize) -> Rate {
    black_box(work());
    let mut secs: Vec<f64> = (0..REPS)
        .map(|_| {
            let t = Instant::now();
            black_box(work());
            t.elapsed().as_secs_f64()
        })
        .collect();
    secs.sort_by(f64::total_cmp);
    let r = |s: f64| bytes as f64 / MIB / s;
    Rate {
        median_mib_s: r(secs[REPS / 2]),
        min_mib_s: r(secs[REPS - 1]),
        max_mib_s: r(secs[0]),
    }
}

#[derive(Serialize)]
pub struct Throughput {
    pub label: String,
    pub bytes: usize,
    pub cut_only: Rate,
    pub cut_and_hash: Rate,
}

fn throughput(label: &str, files: &[&[u8]], p: Params, key: &[u8; 32]) -> Throughput {
    let bytes = files.iter().map(|f| f.len()).sum();
    Throughput {
        label: label.to_string(),
        bytes,
        cut_only: rate(bytes, || {
            files.iter().map(|f| cut_lengths(f, p).len()).sum()
        }),
        cut_and_hash: rate(bytes, || {
            files.iter().map(|f| chunk_ids(f, p, key).len()).sum()
        }),
    }
}

/// Keyed BLAKE3 over whole files, no chunking: the ceiling for cut_and_hash.
pub fn hash_only(ds: &Dataset, key: &[u8; 32]) -> Rate {
    let bytes = ds.small_bytes() + ds.big.len();
    rate(bytes, || {
        let small = ds
            .small
            .iter()
            .map(|f| blake3::keyed_hash(key, f).as_bytes()[0] as usize);
        small.sum::<usize>() + blake3::keyed_hash(key, &ds.big).as_bytes()[0] as usize
    })
}

#[derive(Serialize)]
pub struct ChunkStats {
    pub chunks: usize,
    pub mean_len: usize,
    /// Cuts forced by the max size rather than found in the content.
    pub at_max: usize,
    /// Small files that fit in one chunk.
    pub single_chunk_files: usize,
    /// Chunks in the 64 MiB file, scaled to 1 GiB: index rows per GiB of data.
    pub chunks_per_gib: usize,
}

fn chunk_stats(ds: &Dataset, p: Params) -> ChunkStats {
    let small: Vec<Vec<usize>> = ds.small.iter().map(|f| cut_lengths(f, p)).collect();
    let big = cut_lengths(&ds.big, p);
    let all = || small.iter().flatten().chain(&big);
    let chunks = all().count();
    ChunkStats {
        chunks,
        mean_len: all().sum::<usize>() / chunks,
        at_max: all().filter(|&&l| l == p.max).count(),
        single_chunk_files: small.iter().filter(|c| c.len() == 1).count(),
        chunks_per_gib: big.len() * 1024 * 1024 * 1024 / ds.big.len(),
    }
}

#[derive(Serialize)]
pub struct SizeResult {
    pub params: Params,
    pub stats: ChunkStats,
    pub throughput: Vec<Throughput>,
    pub edits: EditCosts,
}

pub fn measure_size(ds: &Dataset, avg: usize, key: &[u8; 32]) -> SizeResult {
    let p = Params::from_avg(avg);
    let small: Vec<&[u8]> = ds.small.iter().map(Vec::as_slice).collect();
    let all: Vec<&[u8]> = small.iter().copied().chain([ds.big.as_slice()]).collect();
    SizeResult {
        params: p,
        stats: chunk_stats(ds, p),
        throughput: vec![
            throughput("all files", &all, p, key),
            throughput("2,000 small files", &small, p, key),
            throughput("64 MiB file", &[&ds.big], p, key),
        ],
        edits: edit_costs(&ds.big, |d| chunk_ids(d, p, key)),
    }
}

/// The same edits with fixed 128 KiB blocks, Syncthing's block size.
pub fn fixed_baseline(big: &[u8], key: &[u8; 32]) -> EditCosts {
    edit_costs(big, |d| fixed_ids(d, FIXED_BLOCK, key))
}
