//! Spike M1 (b): FastCDC chunking with BLAKE3 keyed chunk ids.
//!
//! The library holds the pieces the measurements depend on, so they can be
//! tested: chunking, the edit cases, and how many bytes an edit costs.

pub mod edits;

use std::collections::HashSet;

use fastcdc::v2020::FastCDC;

pub const KIB: usize = 1024;

/// Bytes one chunk-list entry takes on the wire: a 32-byte id plus a u64 length.
pub const ENTRY_BYTES: usize = 32 + 8;

/// Chunk size limits. The plan's starting point is min 16, avg 64, max 256 KiB,
/// so every option keeps the same min = avg / 4 and max = avg * 4 shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Params {
    pub min: usize,
    pub avg: usize,
    pub max: usize,
}

impl Params {
    pub fn from_avg(avg: usize) -> Self {
        Self {
            min: avg / 4,
            avg,
            max: avg * 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkRef {
    pub id: [u8; 32],
    pub len: usize,
}

/// Content-defined cut points only, no hashing. Returns chunk lengths.
pub fn cut_lengths(data: &[u8], p: Params) -> Vec<usize> {
    FastCDC::new(data, p.min, p.avg, p.max)
        .map(|c| c.length)
        .collect()
}

/// Content-defined chunks with keyed BLAKE3 ids, as the engine will make them.
pub fn chunk_ids(data: &[u8], p: Params, key: &[u8; 32]) -> Vec<ChunkRef> {
    FastCDC::new(data, p.min, p.avg, p.max)
        .map(|c| ChunkRef {
            id: *blake3::keyed_hash(key, &data[c.offset..c.offset + c.length]).as_bytes(),
            len: c.length,
        })
        .collect()
}

/// Fixed-size blocks (Syncthing uses 128 KiB), the baseline content-defined
/// chunking has to beat on inserts.
pub fn fixed_ids(data: &[u8], block: usize, key: &[u8; 32]) -> Vec<ChunkRef> {
    data.chunks(block)
        .map(|b| ChunkRef {
            id: *blake3::keyed_hash(key, b).as_bytes(),
            len: b.len(),
        })
        .collect()
}

/// What one edit costs to send to a peer that holds the old version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Delta {
    /// Chunks in the new version the peer does not have (counted once each).
    pub new_chunks: usize,
    /// Bytes of those chunks: the file data that must travel.
    pub new_bytes: usize,
    /// Chunk count of the new version.
    pub total_chunks: usize,
    /// Whole new chunk list, if the file entry is sent in full.
    pub full_list_bytes: usize,
    /// Only the changed run of the chunk list (a splice: offset, removed count
    /// and the new entries), if the protocol sends list edits.
    pub splice_list_bytes: usize,
}

impl Delta {
    pub fn wire_full(&self) -> usize {
        self.new_bytes + self.full_list_bytes
    }

    pub fn wire_splice(&self) -> usize {
        self.new_bytes + self.splice_list_bytes
    }
}

/// Header of a list splice: start index, removed count, added count, as u64s.
const SPLICE_HEADER: usize = 3 * 8;

pub fn delta(old: &[ChunkRef], new: &[ChunkRef]) -> Delta {
    let have: HashSet<[u8; 32]> = old.iter().map(|c| c.id).collect();
    let mut sent: HashSet<[u8; 32]> = HashSet::new();
    let (mut new_chunks, mut new_bytes) = (0, 0);
    for c in new {
        if !have.contains(&c.id) && sent.insert(c.id) {
            new_chunks += 1;
            new_bytes += c.len;
        }
    }
    let (start, end) = changed_run(old, new);
    let splice_list_bytes = if start == end && old.len() == new.len() {
        0
    } else {
        SPLICE_HEADER + (end - start) * ENTRY_BYTES
    };
    Delta {
        new_chunks,
        new_bytes,
        total_chunks: new.len(),
        full_list_bytes: new.len() * ENTRY_BYTES,
        splice_list_bytes,
    }
}

/// Range [start, end) of `new` that differs from `old` once the common prefix
/// and the common suffix are removed.
fn changed_run(old: &[ChunkRef], new: &[ChunkRef]) -> (usize, usize) {
    let prefix = old
        .iter()
        .zip(new)
        .take_while(|(a, b)| a.id == b.id)
        .count();
    let max_suffix = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a.id == b.id)
        .count();
    (prefix, new.len() - suffix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edits::{insert_at, overwrite_at, seeded_bytes};

    const KEY: [u8; 32] = [7; 32];

    fn data(len: usize) -> Vec<u8> {
        seeded_bytes(b"test data", len)
    }

    #[test]
    fn identical_data_costs_nothing() {
        let d = data(4 * 1024 * KIB);
        let a = chunk_ids(&d, Params::from_avg(16 * KIB), &KEY);
        let got = delta(&a, &a);
        assert_eq!(
            (got.new_chunks, got.new_bytes, got.splice_list_bytes),
            (0, 0, 0)
        );
        assert_eq!(got.full_list_bytes, a.len() * ENTRY_BYTES);
    }

    #[test]
    fn chunks_cover_the_input_within_limits() {
        let d = data(4 * 1024 * KIB);
        let p = Params::from_avg(16 * KIB);
        let lens = cut_lengths(&d, p);
        assert_eq!(lens.iter().sum::<usize>(), d.len());
        let (last, rest) = lens.split_last().unwrap();
        assert!(rest.iter().all(|&l| l >= p.min && l <= p.max));
        assert!(*last <= p.max);
    }

    #[test]
    fn small_overwrite_touches_one_or_two_chunks() {
        let p = Params::from_avg(16 * KIB);
        let old = data(4 * 1024 * KIB);
        let new = overwrite_at(&old, old.len() / 2, &seeded_bytes(b"edit", 4 * KIB));
        let got = delta(&chunk_ids(&old, p, &KEY), &chunk_ids(&new, p, &KEY));
        assert!((1..=3).contains(&got.new_chunks), "{got:?}");
        assert!(
            got.new_bytes >= 4 * KIB && got.new_bytes <= 3 * p.max,
            "{got:?}"
        );
        assert!(
            got.splice_list_bytes <= SPLICE_HEADER + 3 * ENTRY_BYTES,
            "{got:?}"
        );
    }

    #[test]
    fn insert_shifts_fixed_blocks_but_not_cdc_chunks() {
        let old = data(4 * 1024 * KIB);
        let new = insert_at(&old, old.len() / 2, &seeded_bytes(b"edit", 4 * KIB));
        let cdc = delta(
            &chunk_ids(&old, Params::from_avg(16 * KIB), &KEY),
            &chunk_ids(&new, Params::from_avg(16 * KIB), &KEY),
        );
        let fixed = delta(
            &fixed_ids(&old, 128 * KIB, &KEY),
            &fixed_ids(&new, 128 * KIB, &KEY),
        );
        assert!(cdc.new_bytes < 128 * KIB, "{cdc:?}");
        // Every fixed block after the insert point moves, so about half the file.
        assert!(fixed.new_bytes > old.len() / 2 - 128 * KIB, "{fixed:?}");
    }

    #[test]
    fn changed_run_handles_growth_and_shrink() {
        let c = |b: u8| ChunkRef {
            id: [b; 32],
            len: 1,
        };
        let old = [c(1), c(2), c(3)];
        assert_eq!(changed_run(&old, &[c(1), c(9), c(9), c(3)]), (1, 3));
        assert_eq!(changed_run(&old, &[c(1), c(3)]), (1, 1));
        assert_eq!(changed_run(&old, &old), (3, 3));
        // Repeated ids: prefix and suffix must not overlap.
        assert_eq!(changed_run(&[c(1), c(1)], &[c(1), c(1), c(1)]), (2, 3));
    }
}
