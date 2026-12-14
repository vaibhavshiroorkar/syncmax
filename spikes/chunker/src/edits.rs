//! The edits the spike applies to the big file, with seeded bytes so every run
//! measures the same change.

/// Deterministic bytes from a label, via the BLAKE3 extendable output.
pub fn seeded_bytes(label: &[u8], len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    blake3::Hasher::new()
        .update(label)
        .finalize_xof()
        .fill(&mut out);
    out
}

/// Same length, `patch` written over the bytes at `offset`.
pub fn overwrite_at(data: &[u8], offset: usize, patch: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    out[offset..offset + patch.len()].copy_from_slice(patch);
    out
}

/// `patch` inserted at `offset`; everything after it shifts.
pub fn insert_at(data: &[u8], offset: usize, patch: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + patch.len());
    out.extend_from_slice(&data[..offset]);
    out.extend_from_slice(patch);
    out.extend_from_slice(&data[offset..]);
    out
}

/// `len` bytes removed at `offset`.
pub fn delete_at(data: &[u8], offset: usize, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() - len);
    out.extend_from_slice(&data[..offset]);
    out.extend_from_slice(&data[offset + len..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_change_what_they_say() {
        let d: Vec<u8> = (0..10).collect();
        assert_eq!(
            overwrite_at(&d, 2, &[99, 99]),
            [0, 1, 99, 99, 4, 5, 6, 7, 8, 9]
        );
        assert_eq!(insert_at(&d, 2, &[99]), [0, 1, 99, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(delete_at(&d, 2, 3), [0, 1, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn seeded_bytes_are_stable() {
        assert_eq!(seeded_bytes(b"x", 16), seeded_bytes(b"x", 16));
        assert_ne!(seeded_bytes(b"x", 16), seeded_bytes(b"y", 16));
    }
}
