//! Types every Syncmax crate shares: ids, version vectors and file entries.

mod entry;
mod ids;
mod version;

pub use entry::{ChunkRef, Entry, Mtime};
pub use ids::{ChunkId, DeviceId, FolderId, ParseIdError};
pub use version::{Order, VersionVector};

pub mod log;
pub mod time;
