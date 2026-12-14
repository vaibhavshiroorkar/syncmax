//! memprobe: runs one workload per process and prints its memory footprint.
//! CI runs it in the iOS simulator with `xcrun simctl spawn`. One process per
//! case keeps each peak separate, since the kernel's peak never resets.
//!
//! Usage:
//!   memprobe gen <path> <MiB>    write seeded test data
//!   memprobe idle                footprint of the process doing nothing
//!   memprobe stream <path>       chunk + hash through a bounded buffer
//!   memprobe whole <path>        read the whole file first (instrument check)

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use spike_ios_core::{chunk_file_streaming, chunk_file_whole, data, footprint};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let Some(before) = footprint::read() else {
        eprintln!("memprobe: this platform reports no footprint");
        return ExitCode::FAILURE;
    };
    let start = Instant::now();
    let work = match args.get(1..).unwrap_or_default() {
        [mode, path, mib] if mode == "gen" => generate(Path::new(path), mib),
        [mode] if mode == "idle" => Ok((0, 0)),
        [mode, path] if mode == "stream" => summarize(chunk_file_streaming(Path::new(path))),
        [mode, path] if mode == "whole" => summarize(chunk_file_whole(Path::new(path))),
        _ => Err("usage: memprobe gen <path> <MiB> | idle | stream <path> | whole <path>".into()),
    };
    let millis = start.elapsed().as_secs_f64() * 1000.0;
    let (bytes, chunks) = match work {
        Ok(v) => v,
        Err(e) => {
            eprintln!("memprobe: {e}");
            return ExitCode::FAILURE;
        }
    };
    let after = footprint::read().expect("footprint was readable at start");
    if after.peak == 0 {
        eprintln!("memprobe: the kernel returned no footprint peak (task_vm_info below rev 3)");
        return ExitCode::FAILURE;
    }
    println!(
        "SPIKE_RESULT mode={} bytes={bytes} chunks={chunks} millis={millis:.1} \
         start_footprint={} end_footprint={} peak_footprint={} peak_minus_start={}",
        args[1],
        before.now,
        after.now,
        after.peak,
        after.peak.saturating_sub(before.now),
    );
    ExitCode::SUCCESS
}

fn generate(path: &Path, mib: &str) -> Result<(u64, u64), String> {
    let bytes = mib
        .parse::<u64>()
        .map_err(|e| format!("bad MiB {mib:?}: {e}"))?
        << 20;
    data::write_seeded(path, bytes).map_err(|e| e.to_string())?;
    Ok((bytes, 0))
}

fn summarize(r: std::io::Result<Vec<spike_ios_core::ChunkRef>>) -> Result<(u64, u64), String> {
    let refs = r.map_err(|e| e.to_string())?;
    Ok((refs.iter().map(|c| c.len).sum(), refs.len() as u64))
}
