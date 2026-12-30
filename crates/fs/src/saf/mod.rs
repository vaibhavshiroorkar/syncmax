//! A folder in Android's Storage Access Framework (SAF), seen through
//! [`Fs`] (M4 plan, choice 5).
//!
//! SAF has no rename that refuses to replace, and its provider may change a
//! name it is given (it adds " (1)", or swaps characters FAT refuses). So
//! the Fs rules are built here, in Rust, from single provider calls
//! ([`SafOps`]): the Android app implements `SafOps` over JNI, and the
//! tests use a fake provider that behaves like Android's
//! `FileSystemProvider` (A: from its AOSP source, checked on the emulator by
//! the conformance suite).
//!
//! How each rule holds:
//!
//! - A move checks the target is free, and the provider's move refuses an
//!   existing name. A rename that the provider turned into another name is
//!   undone and reported as `AlreadyExists`.
//! - A move to another folder under another name renames inside a private
//!   folder first (the temp file's own, or a new one under
//!   `.syncmax/stage/`), where no other name can clash. If a later step
//!   fails, the file is put back where it was. A user file never passes
//!   through `.syncmax/tmp/`, which start-up wipes; `.syncmax/stage/` is
//!   never wiped.
//! - A provider delete of a folder takes everything in it, so an empty
//!   folder is first moved into a stage folder and checked again there.

mod moves;

#[cfg(test)]
mod fake;
#[cfg(test)]
mod tests;

use std::io::{self, Read};

use rand::Rng;
use syncmax_types::Mtime;

use crate::{
    FileMeta, Fs, MARKER, META_DIR, ReadSeek, TMP_DIR, TempFile, check_rel, is_owned, refuse,
};

/// Where a multi-step move parks a file. Never wiped: a file left here by
/// a crash is still a user's file.
pub const STAGE_DIR: &str = ".syncmax/stage";

/// What the provider says about one document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Node {
    pub dir: bool,
    pub size: u64,
    pub mtime: Mtime,
}

/// Single SAF provider calls. Paths are folder-relative with `/`; "" is
/// the tree's root. None of these protect a file on their own; [`SafFs`]
/// builds the rules from them.
pub trait SafOps: Send + Sync {
    fn stat(&self, path: &str) -> io::Result<Option<Node>>;
    /// The children of folder `dir`, by name. `NotFound` if it is missing.
    fn list(&self, dir: &str) -> io::Result<Vec<(String, Node)>>;
    /// Make an empty file or folder `name` in `dir`. Returns the path the
    /// provider gave it, which may differ from the one asked for.
    fn create(&self, dir: &str, name: &str, folder: bool) -> io::Result<String>;
    /// Rename in place. Returns the path the provider gave it, which may
    /// differ from the one asked for.
    fn rename(&self, path: &str, name: &str) -> io::Result<String>;
    /// Move into folder `to_dir`, keeping the name. `AlreadyExists` if the
    /// name is taken there.
    fn move_to(&self, path: &str, to_dir: &str) -> io::Result<()>;
    /// Delete a file, or a folder with everything in it.
    fn delete(&self, path: &str) -> io::Result<()>;
    fn open_read(&self, path: &str) -> io::Result<Box<dyn ReadSeek>>;
    /// Open an existing file to write at offsets; does not truncate.
    fn open_write(&self, path: &str) -> io::Result<Box<dyn TempFile>>;
}

pub struct SafFs<O> {
    ops: O,
}

impl<O: SafOps> SafFs<O> {
    pub fn new(ops: O) -> Self {
        Self { ops }
    }

    pub fn ops(&self) -> &O {
        &self.ops
    }

    fn walk_dir(
        &self,
        dir: &str,
        skip: &mut dyn FnMut(&str) -> bool,
        visit: &mut dyn FnMut(FileMeta),
    ) -> io::Result<()> {
        for (name, node) in self.ops.list(dir)? {
            let path = join(dir, &name);
            if path == META_DIR {
                continue;
            }
            if node.dir {
                if !skip(&path) {
                    self.walk_dir(&path, skip, visit)?;
                }
            } else {
                visit(FileMeta {
                    path,
                    size: node.size,
                    mtime: node.mtime,
                });
            }
        }
        Ok(())
    }
}

/// A new random name, for temp and stage folders.
fn unique(dir: &str) -> String {
    format!("{dir}/{:016x}", rand::rng().random::<u64>())
}

pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// (folder, name) of a path; the folder of a top-level file is "".
pub(crate) fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn not_found(path: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, path.to_string())
}

impl<O: SafOps> Fs for SafFs<O> {
    fn marker_matches(&self, expected: &str) -> io::Result<bool> {
        if self.ops.stat(MARKER)?.is_none() {
            return Ok(false);
        }
        let mut text = String::new();
        self.ops.open_read(MARKER)?.read_to_string(&mut text)?;
        Ok(text.trim() == expected)
    }

    fn write_marker(&self, text: &str) -> io::Result<()> {
        // The marker is Syncmax's own file: replace it by delete and create.
        // A crash in between leaves no marker, which stops the folder (rule
        // 6), the safe side.
        if self.ops.stat(MARKER)?.is_some() {
            self.ops.delete(MARKER)?;
        }
        let (dir, name) = split(MARKER);
        self.mkdirs(dir)?;
        self.create_exact(dir, name, false)?;
        let mut f = self.ops.open_write(MARKER)?;
        f.write_at(0, text.as_bytes())?;
        f.sync()
    }

    fn walk(&self, visit: &mut dyn FnMut(FileMeta)) -> io::Result<()> {
        self.walk_dir("", &mut |_| false, visit)
    }

    fn walk_except(
        &self,
        skip: &mut dyn FnMut(&str) -> bool,
        visit: &mut dyn FnMut(FileMeta),
    ) -> io::Result<()> {
        self.walk_dir("", skip, visit)
    }

    fn stat(&self, path: &str) -> io::Result<Option<FileMeta>> {
        check_rel(path)?;
        Ok(match self.ops.stat(path)? {
            Some(n) if !n.dir => Some(FileMeta {
                path: path.to_string(),
                size: n.size,
                mtime: n.mtime,
            }),
            _ => None,
        })
    }

    fn open_read(&self, path: &str) -> io::Result<Box<dyn ReadSeek>> {
        check_rel(path)?;
        match self.ops.stat(path)? {
            Some(n) if !n.dir => self.ops.open_read(path),
            _ => Err(not_found(path)),
        }
    }

    fn create_temp(&self) -> io::Result<(String, Box<dyn TempFile>)> {
        // Each temp file sits alone in its own folder, so it can take its
        // final name there without meeting another file (see moves.rs).
        let dir = unique(TMP_DIR);
        self.mkdirs(&dir)?;
        let path = self.create_exact(&dir, "t", false)?;
        let f = self.ops.open_write(&path)?;
        Ok((path, f))
    }

    fn rename_noreplace(&self, from: &str, to: &str) -> io::Result<()> {
        check_rel(from)?;
        check_rel(to)?;
        self.move_noreplace(from, to)
    }

    fn set_mtime(&self, path: &str, _mtime: Mtime) -> io::Result<()> {
        // MediaProvider refuses to set times on a file the storage provider
        // made (keeps_mtime). Still fail for a missing file, as elsewhere.
        match self.stat(path)? {
            Some(_) => Ok(()),
            None => Err(not_found(path)),
        }
    }

    fn keeps_mtime(&self) -> bool {
        false
    }

    fn remove_owned(&self, path: &str) -> io::Result<()> {
        if !is_owned(path) {
            return Err(refuse(path));
        }
        match self.ops.stat(path)? {
            None => Err(not_found(path)),
            // A provider delete of a folder takes its contents too.
            Some(n) if n.dir => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{path} is a folder"),
            )),
            Some(_) => self.ops.delete(path),
        }
    }

    fn clear_tmp(&self) -> io::Result<()> {
        if self.ops.stat(TMP_DIR)?.is_some() {
            self.ops.delete(TMP_DIR)?;
        }
        Ok(())
    }

    fn prune_empty_dirs(&self, path: &str) -> io::Result<()> {
        check_rel(path)?;
        let mut rel = path;
        while let Some((parent, _)) = rel.rsplit_once('/') {
            if !self.drop_empty_dir(parent)? {
                break;
            }
            rel = parent;
        }
        Ok(())
    }

    fn is_dir(&self, path: &str) -> io::Result<bool> {
        check_rel(path)?;
        Ok(self.ops.stat(path)?.is_some_and(|n| n.dir))
    }

    fn make_dir(&self, path: &str) -> io::Result<()> {
        check_rel(path)?;
        if self.ops.stat(path)?.is_some() {
            return Err(moves::exists_err(path));
        }
        let (parent, name) = split(path);
        self.mkdirs(parent)?;
        self.create_exact(parent, name, true).map(drop)
    }

    fn remove_empty_dir(&self, path: &str) -> io::Result<bool> {
        check_rel(path)?;
        self.drop_empty_dir(path)
    }

    fn move_dir_noreplace(&self, from: &str, to: &str) -> io::Result<()> {
        if !self.is_dir(from)? {
            return Err(not_found(from));
        }
        check_rel(to)?;
        self.move_noreplace(from, to)
    }
}
