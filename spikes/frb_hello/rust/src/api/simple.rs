use std::time::Instant;

#[flutter_rust_bridge::frb(sync)] // Synchronous mode for simplicity of the demo
pub fn greet(name: String) -> String {
    format!("Hello, {name}!")
}

#[flutter_rust_bridge::frb(init)]
pub fn init_app() {
    // Default utilities - feel free to customize
    flutter_rust_bridge::setup_default_user_utils();
}

/// Smallest useful sync call, for timing the bridge itself.
#[flutter_rust_bridge::frb(sync)]
pub fn add_one(x: u64) -> u64 {
    x + 1
}

/// Same, with a type that maps to a plain Dart int instead of BigInt.
#[flutter_rust_bridge::frb(sync)]
pub fn add_one_u32(x: u32) -> u32 {
    x + 1
}

pub struct ChunkBench {
    pub bytes: u64,
    pub chunks: u32,
    pub millis: f64,
    pub mib_per_s: f64,
}

/// Chunks `mib` MiB of seeded bytes with the D11 sizes (min 8, avg 32,
/// max 128 KiB) and keyed BLAKE3 ids. Not marked sync, so Dart gets a Future
/// and the work runs on the bridge's worker pool, off the UI thread.
pub fn chunk_bench(mib: u32) -> ChunkBench {
    let mut data = vec![0u8; mib as usize * 1024 * 1024];
    blake3::Hasher::new()
        .update(b"frb spike data, seed 42")
        .finalize_xof()
        .fill(&mut data);
    let key = blake3::derive_key("syncmax spike M1d chunk key", b"seed 42");
    let start = Instant::now();
    let mut chunks = 0u32;
    for c in fastcdc::v2020::FastCDC::new(&data, 8 * 1024, 32 * 1024, 128 * 1024) {
        std::hint::black_box(blake3::keyed_hash(
            &key,
            &data[c.offset..c.offset + c.length],
        ));
        chunks += 1;
    }
    let secs = start.elapsed().as_secs_f64();
    ChunkBench {
        bytes: data.len() as u64,
        chunks,
        millis: secs * 1000.0,
        mib_per_s: mib as f64 / secs,
    }
}
