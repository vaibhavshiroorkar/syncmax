//! Moves, renames and folder changes on SAF, built so that no step can
//! replace or drop a file (see the module notes in mod.rs).

use std::io;

use super::{STAGE_DIR, SafFs, SafOps, join, split, unique};
use crate::TMP_DIR;

pub(super) fn exists_err(path: &str) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, path.to_string())
}

impl<O: SafOps> SafFs<O> {
    /// Make `name` in `dir`, failing unless the provider kept that exact
    /// name. Returns its path.
    pub(super) fn create_exact(&self, dir: &str, name: &str, folder: bool) -> io::Result<String> {
        let want = join(dir, name);
        let got = self.ops.create(dir, name, folder)?;
        if got != want {
            // The name was taken meanwhile, or the provider changed it. What
            // it made is new and ours; a folder is checked empty first.
            self.remove_empty_or_file(&got)?;
            let kind = if self.ops.stat(&want)?.is_some() {
                io::ErrorKind::AlreadyExists
            } else {
                io::ErrorKind::InvalidInput
            };
            return Err(io::Error::new(
                kind,
                format!("the provider made {got} for {want}"),
            ));
        }
        Ok(got)
    }

    fn remove_empty_or_file(&self, path: &str) -> io::Result<()> {
        match self.ops.stat(path)? {
            Some(n) if n.dir => {
                self.drop_empty_dir(path)?;
            }
            Some(_) => self.ops.delete(path)?,
            None => {}
        }
        Ok(())
    }

    /// Make folder `dir` and any missing parents.
    pub(super) fn mkdirs(&self, dir: &str) -> io::Result<()> {
        if dir.is_empty() {
            return Ok(());
        }
        match self.ops.stat(dir)? {
            Some(n) if n.dir => return Ok(()),
            Some(_) => return Err(exists_err(dir)),
            None => {}
        }
        let (parent, name) = split(dir);
        self.mkdirs(parent)?;
        match self.create_exact(parent, name, true) {
            Ok(_) => Ok(()),
            // Made by someone else in between: fine if it is a folder.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => match self.ops.stat(dir)? {
                Some(n) if n.dir => Ok(()),
                _ => Err(e),
            },
            Err(e) => Err(e),
        }
    }

    /// The whole of `rename_noreplace`, after the path checks.
    pub(super) fn move_noreplace(&self, from: &str, to: &str) -> io::Result<()> {
        if self.ops.stat(from)?.is_none() {
            return Err(io::Error::new(io::ErrorKind::NotFound, from.to_string()));
        }
        if self.ops.stat(to)?.is_some() {
            return Err(exists_err(to));
        }
        let (from_dir, from_name) = split(from);
        let (to_dir, to_name) = split(to);
        self.mkdirs(to_dir)?;
        if from_dir == to_dir {
            self.rename_in(from, to_name)
        } else if from_name == to_name {
            self.ops.move_to(from, to_dir)
        } else {
            self.move_renamed(from, to_dir, to_name)
        }
    }

    /// Rename in place, never onto a taken name.
    fn rename_in(&self, path: &str, name: &str) -> io::Result<()> {
        let (dir, old) = split(path);
        let want = join(dir, name);
        if self.ops.stat(&want)?.is_some() {
            return Err(exists_err(&want));
        }
        let got = self.ops.rename(path, name)?;
        if got == want {
            return Ok(());
        }
        // The provider picked another name: a file took this one in
        // between, or the provider changed it. Undo.
        let back = self.ops.rename(&got, old)?;
        if back != path {
            return Err(io::Error::other(format!(
                "renaming {path} to {name} gave {got}, and undoing it gave {back}"
            )));
        }
        if self.ops.stat(&want)?.is_some() {
            Err(exists_err(&want))
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("the provider will not name a file {want}"),
            ))
        }
    }

    /// Move to another folder under another name. The rename happens in a
    /// folder only this move uses: a temp file's own, or a new stage folder.
    fn move_renamed(&self, from: &str, to_dir: &str, to_name: &str) -> io::Result<()> {
        let (from_dir, from_name) = split(from);
        let own = is_temp(from);
        let home = if own {
            from_dir.to_string()
        } else {
            let stage = unique(STAGE_DIR);
            self.mkdirs(&stage)?;
            if let Err(e) = self.ops.move_to(from, &stage) {
                self.ops.delete(&stage)?;
                return Err(e);
            }
            stage
        };
        let at = join(&home, from_name);
        let done = self
            .rename_in(&at, to_name)
            .and_then(|()| self.ops.move_to(&join(&home, to_name), to_dir));
        match done {
            Ok(()) => self.ops.delete(&home),
            Err(e) => match self.put_back(&home, from, to_name, own) {
                Ok(()) => Err(e),
                Err(u) => Err(io::Error::other(format!(
                    "{e}; putting {from} back also failed ({u}); the file is in {home}"
                ))),
            },
        }
    }

    /// Undo a `move_renamed` that failed after the file reached `home`:
    /// give it its old name and, if it was staged, move it home again.
    fn put_back(&self, home: &str, from: &str, to_name: &str, own: bool) -> io::Result<()> {
        let (from_dir, from_name) = split(from);
        let renamed = join(home, to_name);
        if to_name != from_name && self.ops.stat(&renamed)?.is_some() {
            self.rename_in(&renamed, from_name)?;
        }
        if !own {
            self.ops.move_to(&join(home, from_name), from_dir)?;
            self.ops.delete(home)?;
        }
        Ok(())
    }

    /// Remove `dir` if it is an empty folder; true if it was removed. The
    /// provider's delete takes a folder's contents too, so the folder is
    /// moved aside first and checked again: a file that arrived in between
    /// goes back with its folder.
    pub(super) fn drop_empty_dir(&self, dir: &str) -> io::Result<bool> {
        match self.ops.list(dir) {
            Ok(kids) if kids.is_empty() => {}
            Ok(_) => return Ok(false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        }
        let stage = unique(STAGE_DIR);
        self.mkdirs(&stage)?;
        let (parent, name) = split(dir);
        if let Err(e) = self.ops.move_to(dir, &stage) {
            self.ops.delete(&stage)?;
            return Err(e);
        }
        let aside = join(&stage, name);
        if self.ops.list(&aside)?.is_empty() {
            self.ops.delete(&stage)?;
            return Ok(true);
        }
        self.ops.move_to(&aside, parent).map_err(|e| {
            io::Error::other(format!(
                "a file arrived in {dir} while it was being removed, and moving it back failed ({e}); it is in {aside}"
            ))
        })?;
        self.ops.delete(&stage)?;
        Ok(false)
    }
}

/// A temp file made by `create_temp`: `.syncmax/tmp/<id>/t`.
fn is_temp(path: &str) -> bool {
    path.strip_prefix(TMP_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|rest| rest.matches('/').count() == 1)
}
