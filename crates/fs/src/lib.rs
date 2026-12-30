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

use std::any::Any;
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

/// A temp file being filled. Dropping it closes it. `Any` lets a file
/// system find its own kind of temp file again in [`Fs::place_temps`].
pub trait TempFile: Any {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()>;
    /// Make the written bytes durable (fsync).
    fn sync(&mut self) -> io::Result<()>;
}

/// A finished temp file and where it goes (see [`Fs::place_temps`]).
pub struct Placement {
    pub temp: String,
    pub file: Box<dyn TempFile>,
    pub to: String,
    pub mtime: Mtime,
}

/// What became of one [`Placement`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placed {
    /// The file is at its place, with its mtime set.
    Done,
    /// The check rejected the bytes. The temp file is still there.
    BadData,
    /// A file appeared at the place first. The temp file is still there.
    Taken,
}

/// The engine's check of a temp file's bytes, by placement index.
pub type PlaceCheck<'a> = dyn Fn(usize, Box<dyn ReadSeek>) -> io::Result<bool> + Sync + 'a;

/// One placement by rule 1: fsync, read back through `check`, move without
/// replacing, set the mtime.
pub fn place_one(
    fs: &(impl Fs + ?Sized),
    i: usize,
    p: Placement,
    check: &PlaceCheck,
) -> io::Result<Placed> {
    let Placement {
        temp,
        mut file,
        to,
        mtime,
    } = p;
    file.sync()?;
    drop(file);
    place_synced(fs, i, &temp, &to, mtime, check)
}

/// The steps of [`place_one`] after the fsync.
pub(crate) fn place_synced(
    fs: &(impl Fs + ?Sized),
    i: usize,
    temp: &str,
    to: &str,
    mtime: Mtime,
    check: &PlaceCheck,
) -> io::Result<Placed> {
    if !check(i, fs.open_read(temp)?)? {
        return Ok(Placed::BadData);
    }
    match fs.rename_noreplace(temp, to) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(Placed::Taken),
        Err(e) => return Err(e),
    }
    fs.set_mtime(to, mtime)?;
    Ok(Placed::Done)
}

/// The engine's whole view of one folder. Paths are folder-relative with `/`.
pub trait Fs {
    /// True when the folder root exists and holds the marker with this text.
    fn marker_matches(&self, expected: &str) -> io::Result<bool>;
    /// Write the marker (creates `.syncmax/` and the root if needed).
    fn write_marker(&self, text: &str) -> io::Result<()>;

    /// Every regular file under the root, `.syncmax/` excluded, in any order.
    fn walk(&self, visit: &mut dyn FnMut(FileMeta)) -> io::Result<()>;
    /// [`Fs::walk`] without the directories `skip` says true for, nor
    /// anything in them (ignored directories, D28). `skip` sees a
    /// directory before anything inside it. This default walks everything
    /// and drops what is inside a skipped directory; a file system that
    /// can list one directory at a time skips it without listing it.
    fn walk_except(
        &self,
        skip: &mut dyn FnMut(&str) -> bool,
        visit: &mut dyn FnMut(FileMeta),
    ) -> io::Result<()> {
        let mut skipped: std::collections::HashMap<String, bool> = Default::default();
        self.walk(&mut |m| {
            let inside_skipped = m.path.match_indices('/').any(|(i, _)| {
                let dir = &m.path[..i];
                if let Some(s) = skipped.get(dir) {
                    return *s;
                }
                let s = skip(dir);
                skipped.insert(dir.to_string(), s);
                s
            });
            if !inside_skipped {
                visit(m);
            }
        })
    }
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
    /// Place finished temp files, each by [`place_one`]. The places are
    /// distinct and the files independent, so an implementation may handle
    /// them at once. This default does them in turn, so the simulator sees
    /// the same calls as for one file at a time.
    fn place_temps(&self, items: Vec<Placement>, check: &PlaceCheck) -> Vec<io::Result<Placed>> {
        items
            .into_iter()
            .enumerate()
            .map(|(i, p)| place_one(self, i, p, check))
            .collect()
    }
    /// Remove a temp or history file. Refuses any other path.
    fn remove_owned(&self, path: &str) -> io::Result<()>;
    /// Remove every temp file (start-up clean-up after a crash).
    fn clear_tmp(&self) -> io::Result<()>;
    /// Remove empty directories from `path`'s parent upwards, stopping at the
    /// root or at the first directory that is not empty.
    fn prune_empty_dirs(&self, path: &str) -> io::Result<()>;

    /// Whether a directory is at `path`.
    fn is_dir(&self, path: &str) -> io::Result<bool>;
    /// Make directory `path` and any missing parents. Fails with
    /// `AlreadyExists` if anything is there.
    fn make_dir(&self, path: &str) -> io::Result<()>;
    /// Remove `path` if it is an empty directory; true if it was removed.
    fn remove_empty_dir(&self, path: &str) -> io::Result<bool>;
    /// Move a directory with everything in it, all or nothing. Fails with
    /// `AlreadyExists` if anything is at `to`; never merges or replaces.
    /// Creates missing parent directories of `to`.
    fn move_dir_noreplace(&self, from: &str, to: &str) -> io::Result<()>;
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
    fn walk_except(
        &self,
        skip: &mut dyn FnMut(&str) -> bool,
        visit: &mut dyn FnMut(FileMeta),
    ) -> io::Result<()> {
        (**self).walk_except(skip, visit)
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
    fn place_temps(&self, items: Vec<Placement>, check: &PlaceCheck) -> Vec<io::Result<Placed>> {
        (**self).place_temps(items, check)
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
    fn is_dir(&self, path: &str) -> io::Result<bool> {
        (**self).is_dir(path)
    }
    fn make_dir(&self, path: &str) -> io::Result<()> {
        (**self).make_dir(path)
    }
    fn remove_empty_dir(&self, path: &str) -> io::Result<bool> {
        (**self).remove_empty_dir(path)
    }
    fn move_dir_noreplace(&self, from: &str, to: &str) -> io::Result<()> {
        (**self).move_dir_noreplace(from, to)
    }
}
