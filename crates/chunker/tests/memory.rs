//! Chunking a large stream must not allocate in proportion to its size (D14).
//! A counting allocator records the peak of live heap bytes during the run.
#![allow(unsafe_code)] // GlobalAlloc is an unsafe trait; this file only counts.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use syncmax_chunker::{ChunkKey, chunk_stream};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Relaxed) + layout.size();
        PEAK.fetch_max(live, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// Endless pseudo-random bytes, produced on the fly.
struct Noise {
    x: u64,
    left: u64,
}

impl Read for Noise {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = buf.len().min(self.left as usize);
        for b in &mut buf[..n] {
            self.x ^= self.x << 13;
            self.x ^= self.x >> 7;
            self.x ^= self.x << 17;
            *b = (self.x >> 24) as u8;
        }
        self.left -= n as u64;
        Ok(n)
    }
}

#[test]
fn peak_memory_is_flat_in_file_size() {
    let key = ChunkKey([1; 32]);
    let mut peaks = Vec::new();
    for mib in [16u64, 256] {
        let base = LIVE.load(Relaxed);
        PEAK.store(base, Relaxed);
        let s = chunk_stream(
            Noise {
                x: 99,
                left: mib << 20,
            },
            &key,
            |_, _, _| Ok(()),
        )
        .unwrap();
        assert_eq!(s.size, mib << 20);
        peaks.push(PEAK.load(Relaxed) - base);
    }
    // A 16x larger stream may not need more than a few chunks' worth extra.
    assert!(peaks[1] < 1 << 20, "peaks {peaks:?}");
    assert!(
        peaks[1] <= peaks[0] + 4 * syncmax_chunker::MAX_SIZE,
        "peaks {peaks:?}"
    );
}
