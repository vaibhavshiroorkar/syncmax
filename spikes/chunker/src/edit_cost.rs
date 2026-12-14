//! What a 4 KiB edit in the big file costs: once at the middle (the bench's
//! edit) and spread over many positions, since one position is a single sample
//! of a chunk-length distribution.

use chunker_spike::edits::{delete_at, insert_at, overwrite_at, seeded_bytes};
use chunker_spike::{ChunkRef, Delta, KIB, delta};
use serde::Serialize;

pub const EDIT_LEN: usize = 4 * KIB;
pub const POSITIONS: usize = 64;

#[derive(Clone, Copy)]
enum Kind {
    Overwrite,
    Insert,
    Delete,
}

const KINDS: [Kind; 3] = [Kind::Overwrite, Kind::Insert, Kind::Delete];

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Overwrite => "overwrite 4 KiB",
            Kind::Insert => "insert 4 KiB",
            Kind::Delete => "delete 4 KiB",
        }
    }

    fn apply(self, data: &[u8], offset: usize, patch: &[u8]) -> Vec<u8> {
        match self {
            Kind::Overwrite => overwrite_at(data, offset, patch),
            Kind::Insert => insert_at(data, offset, patch),
            Kind::Delete => delete_at(data, offset, patch.len()),
        }
    }
}

#[derive(Serialize)]
pub struct Middle {
    pub edit: &'static str,
    pub delta: Delta,
    pub wire_full: usize,
    pub wire_splice: usize,
}

/// Median, 90th percentile (nearest rank) and maximum over the positions.
#[derive(Serialize)]
pub struct Spread3 {
    pub median: usize,
    pub p90: usize,
    pub max: usize,
}

impl Spread3 {
    fn of(mut v: Vec<usize>) -> Self {
        v.sort_unstable();
        let rank = |q: usize| v[(v.len() * q).div_ceil(100) - 1];
        Self {
            median: rank(50),
            p90: rank(90),
            max: v[v.len() - 1],
        }
    }
}

#[derive(Serialize)]
pub struct Spread {
    pub edit: &'static str,
    pub new_bytes: Spread3,
    pub wire_full: Spread3,
    pub wire_splice: Spread3,
}

#[derive(Serialize)]
pub struct EditCosts {
    pub middle: Vec<Middle>,
    pub spread: Vec<Spread>,
}

/// One offset per equal slot of the file, at a seeded point inside the slot.
/// The jitter keeps the offsets from sharing an alignment with any block size.
fn positions(len: usize) -> impl Iterator<Item = usize> {
    let slot = (len - EDIT_LEN) / POSITIONS;
    (0..POSITIONS).map(move |i| {
        let r = seeded_bytes(format!("spread offset {i}, seed 42").as_bytes(), 8);
        i * slot + (u64::from_le_bytes(r.try_into().unwrap()) % slot as u64) as usize
    })
}

pub fn edit_costs(big: &[u8], ids: impl Fn(&[u8]) -> Vec<ChunkRef>) -> EditCosts {
    let old = ids(big);
    let patch = seeded_bytes(b"syncmax spike edit, seed 42", EDIT_LEN);
    let cost = |kind: Kind, offset: usize| delta(&old, &ids(&kind.apply(big, offset, &patch)));
    let middle = KINDS
        .iter()
        .map(|&k| {
            let d = cost(k, big.len() / 2);
            Middle {
                edit: k.name(),
                delta: d,
                wire_full: d.wire_full(),
                wire_splice: d.wire_splice(),
            }
        })
        .collect();
    let spread = KINDS
        .iter()
        .map(|&k| {
            let ds: Vec<Delta> = positions(big.len()).map(|o| cost(k, o)).collect();
            let pick = |f: fn(&Delta) -> usize| Spread3::of(ds.iter().map(f).collect());
            Spread {
                edit: k.name(),
                new_bytes: pick(|d| d.new_bytes),
                wire_full: pick(Delta::wire_full),
                wire_splice: pick(Delta::wire_splice),
            }
        })
        .collect();
    EditCosts { middle, spread }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_uses_nearest_rank() {
        let s = Spread3::of((1..=10).rev().collect());
        assert_eq!((s.median, s.p90, s.max), (5, 9, 10));
    }

    #[test]
    fn positions_stay_inside_the_file() {
        let len = 1024 * KIB;
        let all: Vec<usize> = positions(len).collect();
        assert_eq!(all.len(), POSITIONS);
        assert!(all.windows(2).all(|w| w[0] < w[1]));
        assert!(*all.last().unwrap() + EDIT_LEN <= len);
    }

    #[test]
    fn positions_do_not_share_one_block_alignment() {
        // Evenly spaced offsets in a power-of-two file all sat 32 bytes before a
        // 128 KiB boundary, so every fixed-block edit straddled two blocks.
        let block = 128 * KIB;
        let len = 64 * 1024 * KIB;
        let straddle = positions(len)
            .filter(|o| o % block + EDIT_LEN > block)
            .count();
        assert!(
            straddle < POSITIONS / 4,
            "{straddle} of {POSITIONS} straddle a block"
        );
    }
}
