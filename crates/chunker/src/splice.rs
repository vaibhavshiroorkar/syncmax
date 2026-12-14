//! Chunk-list splices: a change to a file's chunk list as (start, removed,
//! added). D11 measured that sending the whole list fails the 200 KB edit
//! target, so lists travel as splices.

use syncmax_types::ChunkRef;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Splice {
    /// Index in the base list where the change starts.
    pub start: u32,
    /// Entries of the base list removed from `start` on.
    pub removed: u32,
    /// Entries inserted at `start`.
    pub added: Vec<ChunkRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpliceError;

impl std::fmt::Display for SpliceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "splice does not fit its base list")
    }
}

impl std::error::Error for SpliceError {}

/// Range [start, end) of `new` that differs from `old` once the common prefix
/// and suffix are removed. Prefix and suffix never overlap.
pub fn changed_run(old: &[ChunkRef], new: &[ChunkRef]) -> (usize, usize) {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let max_suffix = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    (prefix, new.len() - suffix)
}

pub fn splice_between(old: &[ChunkRef], new: &[ChunkRef]) -> Splice {
    let (start, end) = changed_run(old, new);
    let suffix = new.len() - end;
    Splice {
        start: start as u32,
        removed: (old.len() - start - suffix) as u32,
        added: new[start..end].to_vec(),
    }
}

pub fn apply_splice(base: &[ChunkRef], s: &Splice) -> Result<Vec<ChunkRef>, SpliceError> {
    let start = s.start as usize;
    let end = start.checked_add(s.removed as usize).ok_or(SpliceError)?;
    if end > base.len() {
        return Err(SpliceError);
    }
    let mut out = Vec::with_capacity(base.len() - s.removed as usize + s.added.len());
    out.extend_from_slice(&base[..start]);
    out.extend_from_slice(&s.added);
    out.extend_from_slice(&base[end..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use syncmax_types::ChunkId;

    fn c(b: u8) -> ChunkRef {
        ChunkRef {
            id: ChunkId([b; 32]),
            len: 1,
        }
    }

    #[test]
    fn changed_run_handles_growth_and_shrink() {
        let old = [c(1), c(2), c(3)];
        assert_eq!(changed_run(&old, &[c(1), c(9), c(9), c(3)]), (1, 3));
        assert_eq!(changed_run(&old, &[c(1), c(3)]), (1, 1));
        assert_eq!(changed_run(&old, &old), (3, 3));
        assert_eq!(changed_run(&[c(1), c(1)], &[c(1), c(1), c(1)]), (2, 3));
    }

    #[test]
    fn bad_splice_is_refused() {
        let s = Splice {
            start: 2,
            removed: 5,
            added: vec![],
        };
        assert_eq!(apply_splice(&[c(1), c(2)], &s), Err(SpliceError));
    }

    proptest! {
        #[test]
        fn splice_round_trips(old in proptest::collection::vec(0u8..4, 0..20),
                              new in proptest::collection::vec(0u8..4, 0..20)) {
            let old: Vec<_> = old.into_iter().map(c).collect();
            let new: Vec<_> = new.into_iter().map(c).collect();
            let s = splice_between(&old, &new);
            prop_assert_eq!(apply_splice(&old, &s).unwrap(), new);
        }
    }
}
