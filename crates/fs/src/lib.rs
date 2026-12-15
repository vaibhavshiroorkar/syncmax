//! File access for the sync engine.
//!
//! The engine sees a folder only through [`Fs`]. Its methods make the
//! never-lose-data rules (ARCHITECTURE, rules 1 and 2) hard to break by
//! accident:
//!
//! - New content is written only to temp files under `.syncmax/tmp/`.
//! - A user path changes only by [`Fs::rename_noreplace`], which never
//!   replaces an existing file. To replace a file, the engine first moves the
//!   old one into history, then moves the new one into the free path.
//! - Only temp files, history files and meta files can be removed.
//!
//! [`StdFs`] is the real file system. [`MemFs`] is the simulator's, and it
//! records any engine call that would break a rule.

pub mod conformance;
mod mem;
pub mod names;
pub mod saf;
mod std_fs;

use std::io::{self, Read, Seek};

pub use mem::{MemFs, Violation};
pub use std_fs::StdFs;
use syncmax_types::Mtime;

/// Folder-relative directory for Syncmax's own files. Scans skip it.
pub const META_DIR: &str = ".syncmax";
pub const TMP_DIR: &str = ".syncmax/tmp";
pub const HISTORY_DIR: &str = ".syncmax/history";
/// Marker file: its absence means the folder is missing (rule 6).
pub const MARKER: &str = ".syncmax/folder-id";

/// What a scan or stat sees for one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMeta {
    /// Folder-relative, `/` separators.
    pub path: String,
    pub size: u64,
    pub mtime: Mtime,
}

pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

/// A temp file being filled. Dropping it closes it.
pub trait TempFile {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()>;
    /// Make the written bytes durable (fsync).
    fn sync(&mut self) -> io::Result<()>;
}

/// The engine's whole view of one folder. Paths are folder-relative with `/`.
pub trait Fs {
    /// True when the folder root exists and holds the marker with this text.
    fn marker_matches(&self, expected: &str) -> io::Result<bool>;
    /// Write the marker (creates `.syncmax/` and the root if needed).
    fn write_marker(&self, text: &str) -> io::Result<()>;

    /// Every regular file under the root, `.syncmax/` excluded, in any order.
    fn walk(&self, visit: &mut dyn FnMut(FileMeta)) -> io::Result<()>;
    fn stat(&self, path: &str) -> io::Result<Option<FileMeta>>;
    fn open_read(&self, path: &str) -> io::Result<Box<dyn ReadSeek>>;

    /// A new empty temp file under `.syncmax/tmp/`; returns its path.
    fn create_temp(&self) -> io::Result<(String, Box<dyn TempFile>)>;
    /// Move a file. Fails with `AlreadyExists` if `to` exists; never replaces.
    /// Creates missing parent directories of `to`.
    fn rename_noreplace(&self, from: &str, to: &str) -> io::Result<()>;
    /// Set a file's modification time. Where [`Fs::keeps_mtime`] is false
    /// this only checks the file exists: the file keeps the time it was
    /// written, and the next scan re-reads it once and records that time
    /// locally (engine scan, `set_file_mtime`), with no new version.
    fn set_mtime(&self, path: &str, mtime: Mtime) -> io::Result<()>;
    /// False where the platform will not let Syncmax set mtimes (Android
    /// SAF: MediaProvider refuses it, V on the API 34 emulator, 2026-12-15).
    fn keeps_mtime(&self) -> bool {
        true
    }
    /// Remove a temp or history file. Refuses any other path.
    fn remove_owned(&self, path: &str) -> io::Result<()>;
    /// Remove every temp file (start-up clean-up after a crash).
    fn clear_tmp(&self) -> io::Result<()>;
    /// Remove empty directories from `path`'s parent upwards, stopping at the
    /// root or at the first directory that is not empty.
    fn prune_empty_dirs(&self, path: &str) -> io::Result<()>;
}

/// True for paths the engine may remove: temp and history files.
pub fn is_owned(path: &str) -> bool {
    path.starts_with(concat!(".syncmax/tmp", "/"))
        || path.starts_with(concat!(".syncmax/history", "/"))
}

/// Refuse a user path that could escape the folder or that no device can
/// store (`..`, empty parts, and the like). Paths under `.syncmax/` are
/// Syncmax's own and are not checked.
pub(crate) fn check_rel(rel: &str) -> io::Result<()> {
    let meta = rel == META_DIR || rel.starts_with(concat!(".syncmax", "/"));
    if meta {
        return Ok(());
    }
    names::check_safe(rel)
        .map_err(|p| io::Error::new(io::ErrorKind::InvalidInput, format!("{rel}: {p}")))
}

fn refuse(path: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("refusing to remove user path {path}"),
    )
}

/// Lets a daemon hold folders of different kinds (a plain path, an Android
/// SAF tree) behind one type, `Box<dyn Fs + Send>`.
impl<T: Fs + ?Sized> Fs for Box<T> {
    fn marker_matches(&self, expected: &str) -> io::Result<bool> {
        (**self).marker_matches(expected)
    }
    fn write_marker(&self, text: &str) -> io::Result<()> {
        (**self).write_marker(text)
    }
    fn walk(&self, visit: &mut dyn FnMut(FileMeta)) -> io::Result<()> {
        (**self).walk(visit)
    }
    fn stat(&self, path: &str) -> io::Result<Option<FileMeta>> {
        (**self).stat(path)
    }
    fn open_read(&self, path: &str) -> io::Result<Box<dyn ReadSeek>> {
        (**self).open_read(path)
    }
    fn create_temp(&self) -> io::Result<(String, Box<dyn TempFile>)> {
        (**self).create_temp()
    }
    fn rename_noreplace(&self, from: &str, to: &str) -> io::Result<()> {
        (**self).rename_noreplace(from, to)
    }
    fn set_mtime(&self, path: &str, mtime: Mtime) -> io::Result<()> {
        (**self).set_mtime(path, mtime)
    }
    fn keeps_mtime(&self) -> bool {
        (**self).keeps_mtime()
    }
    fn remove_owned(&self, path: &str) -> io::Result<()> {
        (**self).remove_owned(path)
    }
    fn clear_tmp(&self) -> io::Result<()> {
        (**self).clear_tmp()
    }
    fn prune_empty_dirs(&self, path: &str) -> io::Result<()> {
        (**self).prune_empty_dirs(path)
    }
}
