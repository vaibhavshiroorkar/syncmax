//! Spike M1 (e): the part of the Rust core that runs inside an iOS File
//! Provider extension when a file is uploaded. It chunks a file with FastCDC
//! at the D11 sizes and hashes each chunk with keyed BLAKE3, the same work the
//! real core does before packing. Throwaway code.

pub mod data;
pub mod footprint;

use std::ffi::{CStr, c_char};
use std::fs::File;
use std::io;
use std::path::Path;

use fastcdc::v2020::{FastCDC, StreamCDC};

/// Chunk sizes from D11.
pub const MIN_CHUNK: usize = 8 * 1024;
pub const AVG_CHUNK: usize = 32 * 1024;
pub const MAX_CHUNK: usize = 128 * 1024;

/// One entry of a file's chunk list: chunk id and length (40 bytes on the wire).
pub struct ChunkRef {
    pub id: [u8; 32],
    pub len: u64,
}

pub fn chunk_key() -> [u8; 32] {
    blake3::derive_key("syncmax spike M1e chunk key", b"seed 42")
}

fn chunk_ref(key: &[u8; 32], data: &[u8]) -> ChunkRef {
    ChunkRef {
        id: *blake3::keyed_hash(key, data).as_bytes(),
        len: data.len() as u64,
    }
}

/// The upload path the core will use: read the file through a buffer of
/// `MAX_CHUNK` bytes, so memory stays flat whatever the file size.
pub fn chunk_file_streaming(path: &Path) -> io::Result<Vec<ChunkRef>> {
    let key = chunk_key();
    let mut refs = Vec::new();
    for chunk in StreamCDC::new(File::open(path)?, MIN_CHUNK, AVG_CHUNK, MAX_CHUNK) {
        let chunk = chunk.map_err(io::Error::other)?;
        refs.push(chunk_ref(&key, &chunk.data));
    }
    Ok(refs)
}

/// The naive path: read the whole file into memory first. The probe runs it
/// to check that the footprint measurement sees a large allocation.
pub fn chunk_file_whole(path: &Path) -> io::Result<Vec<ChunkRef>> {
    let key = chunk_key();
    let data = std::fs::read(path)?;
    Ok(FastCDC::new(&data, MIN_CHUNK, AVG_CHUNK, MAX_CHUNK)
        .map(|c| chunk_ref(&key, &data[c.offset..c.offset + c.length]))
        .collect())
}

/// Result of `spike_chunk_file` for Swift. `status` is 0 on success, 1 for a
/// bad path argument, 2 for an I/O error.
#[repr(C)]
pub struct SpikeChunkResult {
    pub bytes: u64,
    pub chunks: u64,
    pub status: i32,
}

/// C entry point for the File Provider extension: stream-chunk the file at
/// `path` (a NUL-terminated UTF-8 string).
///
/// # Safety
/// `path` must be null or point to a NUL-terminated string that stays valid
/// for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spike_chunk_file(path: *const c_char) -> SpikeChunkResult {
    let fail = |status| SpikeChunkResult {
        bytes: 0,
        chunks: 0,
        status,
    };
    if path.is_null() {
        return fail(1);
    }
    // SAFETY: the caller promises a valid NUL-terminated string.
    let Ok(path) = unsafe { CStr::from_ptr(path) }.to_str() else {
        return fail(1);
    };
    match chunk_file_streaming(Path::new(path)) {
        Ok(refs) => SpikeChunkResult {
            bytes: refs.iter().map(|r| r.len).sum(),
            chunks: refs.len() as u64,
            status: 0,
        },
        Err(_) => fail(2),
    }
}

/// Peak physical footprint of this process in bytes, or 0 where the platform
/// does not report it.
#[unsafe(no_mangle)]
pub extern "C" fn spike_footprint_peak() -> u64 {
    footprint::read().map_or(0, |f| f.peak)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str, len: u64) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("spike-ios-core-{name}.bin"));
        data::write_seeded(&path, len).unwrap();
        path
    }

    #[test]
    fn streaming_and_whole_agree() {
        let path = temp_file("agree", 3 * 1024 * 1024 + 123);
        let a = chunk_file_streaming(&path).unwrap();
        let b = chunk_file_whole(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(a.len(), b.len());
        assert!(
            a.iter()
                .zip(&b)
                .all(|(x, y)| x.id == y.id && x.len == y.len)
        );
        assert_eq!(a.iter().map(|r| r.len).sum::<u64>(), 3 * 1024 * 1024 + 123);
    }

    #[test]
    fn ffi_reports_bytes_and_bad_paths() {
        let path = temp_file("ffi", 1024 * 1024);
        let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        let ok = unsafe { spike_chunk_file(c.as_ptr()) };
        std::fs::remove_file(&path).unwrap();
        assert_eq!((ok.status, ok.bytes), (0, 1024 * 1024));
        assert!(ok.chunks > 0);
        assert_eq!(unsafe { spike_chunk_file(std::ptr::null()) }.status, 1);
        let missing = std::ffi::CString::new("no/such/file").unwrap();
        assert_eq!(unsafe { spike_chunk_file(missing.as_ptr()) }.status, 2);
    }
}
