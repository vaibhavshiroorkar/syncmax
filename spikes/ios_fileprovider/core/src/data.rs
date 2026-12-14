//! Seeded test data, written in 1 MiB blocks so generating a large file does
//! not itself raise the footprint.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

const BLOCK: usize = 1024 * 1024;

pub fn write_seeded(path: &Path, len: u64) -> io::Result<()> {
    let mut xof = blake3::Hasher::new_derive_key("syncmax spike M1e data")
        .update(b"seed 42")
        .finalize_xof();
    let mut out = BufWriter::new(File::create(path)?);
    let mut block = vec![0u8; BLOCK];
    let mut left = len;
    while left > 0 {
        let n = left.min(BLOCK as u64) as usize;
        xof.fill(&mut block[..n]);
        out.write_all(&block[..n])?;
        left -= n as u64;
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_bytes_and_exact_length() {
        let dir = std::env::temp_dir();
        let a = dir.join("spike-ios-data-a.bin");
        let b = dir.join("spike-ios-data-b.bin");
        write_seeded(&a, BLOCK as u64 + 7).unwrap();
        write_seeded(&b, BLOCK as u64 + 7).unwrap();
        let (x, y) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        std::fs::remove_file(&a).unwrap();
        std::fs::remove_file(&b).unwrap();
        assert_eq!(x.len(), BLOCK + 7);
        assert_eq!(x, y);
    }
}
