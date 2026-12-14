//! File entries: what the index and the wire say about one path.

use crate::{ChunkId, DeviceId, VersionVector};

/// Modification time in nanoseconds since the Unix epoch. A hint for the
/// scanner and the conflict tie-break, never used to order versions.
pub type Mtime = i64;

/// One chunk of a file: its id and length (at most 128 KiB, so u32 fits).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkRef {
    pub id: ChunkId,
    pub len: u32,
}

/// One version of one path in a folder.
///
/// `path` is relative to the folder root with `/` separators. The chunk list
/// itself lives in the index (it can be long); the entry carries its hash and
/// length so two entries can be compared without loading it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub mtime: Mtime,
    pub version: VersionVector,
    pub deleted: bool,
    /// Device that made this version.
    pub origin: DeviceId,
    /// Hash of the chunk list; for a tombstone, the hash of an empty list.
    pub list_hash: [u8; 32],
    pub chunk_count: u32,
}

impl Entry {
    /// True when both entries describe the same bytes (or are both deleted),
    /// whatever their versions say.
    pub fn same_content(&self, other: &Entry) -> bool {
        self.deleted == other.deleted
            && (self.deleted || (self.list_hash == other.list_hash && self.size == other.size))
    }
}
