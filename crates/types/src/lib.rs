//! Types every Syncmax crate shares: ids, version vectors and file entries.

mod dir_mark;
mod entry;
mod ids;
mod numbered;
mod version;

pub use dir_mark::{DIR_MARK, dir_mark, marked_dir};
pub use entry::{ChunkRef, Entry, Mtime};
pub use ids::{ChunkId, DeviceId, FolderId, ParseIdError};
pub use numbered::numbered;
pub use version::{Order, VersionVector};

pub mod log;
pub mod time;
