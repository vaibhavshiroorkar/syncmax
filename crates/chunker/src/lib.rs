//! Content-defined chunking with keyed BLAKE3 chunk ids (D11), and the
//! chunk-list splices that carry file changes on the wire.
//!
//! Chunking streams: it reads through a buffer of at most one maximum chunk,
//! so memory does not grow with file size (D14).

mod splice;

use std::io::{self, Read};

use fastcdc::v2020::StreamCDC;
use syncmax_types::{ChunkId, ChunkRef};

pub use splice::{Splice, SpliceError, apply_splice, changed_run, splice_between};

/// Chunk size limits from D11: min 8, average 32, max 128 KiB.
pub const MIN_SIZE: usize = 8 * 1024;
pub const AVG_SIZE: usize = 32 * 1024;
pub const MAX_SIZE: usize = 128 * 1024;

/// Key for chunk ids. Derived from the folder key (see `syncmax-crypto`), so
/// ids mean nothing outside the folder.
#[derive(Clone)]
pub struct ChunkKey(pub [u8; 32]);

impl ChunkKey {
    pub fn id_of(&self, data: &[u8]) -> ChunkId {
        ChunkId(*blake3::keyed_hash(&self.0, data).as_bytes())
    }

    /// True when `data` hashes to `id`. Every chunk from a peer passes this
    /// before it is written anywhere.
    pub fn verify(&self, id: &ChunkId, data: &[u8]) -> bool {
        self.id_of(data) == *id
    }
}

/// Incremental hash of a chunk list, so a list can be hashed while it streams.
#[derive(Default)]
pub struct ListHasher(blake3::Hasher);

impl ListHasher {
    pub fn new() -> Self {
        Self(blake3::Hasher::new_derive_key("syncmax 2026-12 chunk list"))
    }

    pub fn push(&mut self, c: &ChunkRef) {
        self.0.update(c.id.as_bytes());
        self.0.update(&c.len.to_le_bytes());
    }

    pub fn finish(&self) -> [u8; 32] {
        *self.0.finalize().as_bytes()
    }
}

pub fn list_hash<'a>(chunks: impl IntoIterator<Item = &'a ChunkRef>) -> [u8; 32] {
    let mut h = ListHasher::new();
    for c in chunks {
        h.push(c);
    }
    h.finish()
}

/// What chunking a whole file produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub size: u64,
    pub list_hash: [u8; 32],
    pub chunk_count: u32,
}

/// Chunks `reader` to its end. Calls `on_chunk(chunk, offset, bytes)` once per
/// chunk in order; an error from the callback stops the walk.
pub fn chunk_stream<R: Read>(
    reader: R,
    key: &ChunkKey,
    mut on_chunk: impl FnMut(ChunkRef, u64, &[u8]) -> io::Result<()>,
) -> io::Result<Summary> {
    let mut hasher = ListHasher::new();
    let (mut size, mut count) = (0u64, 0u32);
    for item in StreamCDC::new(reader, MIN_SIZE, AVG_SIZE, MAX_SIZE) {
        let chunk = item.map_err(fastcdc_error)?;
        let c = ChunkRef {
            id: key.id_of(&chunk.data),
            len: chunk.length as u32,
        };
        on_chunk(c, chunk.offset, &chunk.data)?;
        hasher.push(&c);
        size += chunk.length as u64;
        count += 1;
    }
    Ok(Summary {
        size,
        list_hash: hasher.finish(),
        chunk_count: count,
    })
}

/// Chunk list of an in-memory buffer (tests and small files).
pub fn chunk_bytes(data: &[u8], key: &ChunkKey) -> Vec<ChunkRef> {
    let mut out = Vec::new();
    chunk_stream(data, key, |c, _, _| {
        out.push(c);
        Ok(())
    })
    .expect("reading from memory cannot fail");
    out
}

fn fastcdc_error(e: fastcdc::v2020::Error) -> io::Error {
    match e {
        fastcdc::v2020::Error::IoError(io) => io,
        other => io::Error::other(format!("chunker: {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: ChunkKey = ChunkKey([7; 32]);

    /// Deterministic pseudo-random bytes (xorshift), so tests need no data files.
    pub(crate) fn noise(seed: u64, len: usize) -> Vec<u8> {
        let mut x = seed | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    }

    #[test]
    fn chunks_cover_input_within_limits() {
        let data = noise(1, 4 << 20);
        let chunks = chunk_bytes(&data, &KEY);
        let total: u64 = chunks.iter().map(|c| c.len as u64).sum();
        assert_eq!(total, data.len() as u64);
        let (last, rest) = chunks.split_last().unwrap();
        assert!(
            rest.iter()
                .all(|c| (MIN_SIZE..=MAX_SIZE).contains(&(c.len as usize)))
        );
        assert!(last.len as usize <= MAX_SIZE);
    }

    #[test]
    fn small_file_is_one_chunk_and_empty_file_none() {
        assert_eq!(chunk_bytes(&noise(2, 5000), &KEY).len(), 1);
        assert!(chunk_bytes(&[], &KEY).is_empty());
    }

    #[test]
    fn ids_depend_on_the_key() {
        let data = noise(3, 1000);
        assert_ne!(KEY.id_of(&data), ChunkKey([8; 32]).id_of(&data));
        assert!(KEY.verify(&KEY.id_of(&data), &data));
        assert!(!KEY.verify(&KEY.id_of(&data), &data[1..]));
    }

    #[test]
    fn stream_summary_matches_list() {
        let data = noise(4, 1 << 20);
        let list = chunk_bytes(&data, &KEY);
        let s = chunk_stream(&data[..], &KEY, |_, _, _| Ok(())).unwrap();
        assert_eq!(s.size, data.len() as u64);
        assert_eq!(s.chunk_count as usize, list.len());
        assert_eq!(s.list_hash, list_hash(&list));
    }

    /// Same cut points as spike M1 (b) used for D11: FastCDC 2020, level 1.
    #[test]
    fn matches_the_spike_cut_points() {
        let data = noise(5, 2 << 20);
        let spike: Vec<usize> = fastcdc::v2020::FastCDC::new(&data, MIN_SIZE, AVG_SIZE, MAX_SIZE)
            .map(|c| c.length)
            .collect();
        let ours: Vec<usize> = chunk_bytes(&data, &KEY)
            .iter()
            .map(|c| c.len as usize)
            .collect();
        assert_eq!(ours, spike);
    }
}
