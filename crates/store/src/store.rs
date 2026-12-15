//! The five calls the cloud peer needs from any storage. No locks, no
//! rename, and no conditional write: D12 found a server that ignores
//! create-only writes, and D18 makes GC safe without them, so the trait
//! does not offer one.

use std::fmt;

/// One stored object as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjMeta {
    /// Path relative to the store's root, `/` separators.
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The object does not exist (or a stale list showed one that is gone).
    NotFound(String),
    /// Simulator only: the device died during this call. The caller stops
    /// and the device restarts.
    Crashed,
    /// Anything else: network, rate limit, server error. Retried later.
    Other(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(p) => write!(f, "not found: {p}"),
            Self::Crashed => write!(f, "device crashed (simulated)"),
            Self::Other(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StoreError {}

pub type StoreResult<T> = std::result::Result<T, StoreError>;

/// Blocking storage access. Every call may fail; callers retry later.
pub trait Store: Send {
    /// Objects under `prefix`, at any depth; never directories. May miss
    /// objects written recently, or show ones deleted recently (D18's S).
    fn list(&self, prefix: &str) -> StoreResult<Vec<ObjMeta>>;
    fn get(&self, path: &str) -> StoreResult<Vec<u8>>;
    /// `len` bytes from `off`; NotFound if the object is gone.
    fn get_range(&self, path: &str, off: u64, len: u64) -> StoreResult<Vec<u8>>;
    /// Write the whole object, replacing any object at `path`.
    fn put(&self, path: &str, data: &[u8]) -> StoreResult<()>;
    /// Delete; a missing object is not an error.
    fn delete(&self, path: &str) -> StoreResult<()>;
}

impl<S: Store + Sync + ?Sized> Store for std::sync::Arc<S> {
    fn list(&self, prefix: &str) -> StoreResult<Vec<ObjMeta>> {
        (**self).list(prefix)
    }
    fn get(&self, path: &str) -> StoreResult<Vec<u8>> {
        (**self).get(path)
    }
    fn get_range(&self, path: &str, off: u64, len: u64) -> StoreResult<Vec<u8>> {
        (**self).get_range(path, off, len)
    }
    fn put(&self, path: &str, data: &[u8]) -> StoreResult<()> {
        (**self).put(path, data)
    }
    fn delete(&self, path: &str) -> StoreResult<()> {
        (**self).delete(path)
    }
}
