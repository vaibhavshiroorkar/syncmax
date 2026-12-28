//! Add files to a folder from the app (D34). Each copy takes the path a
//! synced file takes: a temp file under `.syncmax/tmp`, made durable, then
//! moved into place without replacing anything (rule 1). The copy runs on
//! the folder's own thread, so it never races a scan or a transfer.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use syncmax_daemon::engine::{Engine, Error as EngineError, Result as EngineResult};
use syncmax_daemon::folder::{FolderFs, now};
use syncmax_fs::Fs;
use syncmax_fs::names::{check_safe, check_windows};

use crate::{App, Direction, Error, Result};

/// A file the user picked: the name to give it and its bytes. On a PC the
/// file is opened by path; on Android it comes from the picker as a file
/// descriptor.
#[derive(Debug)]
pub struct Source {
    pub name: String,
    pub file: File,
}

/// A file that was added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    /// Folder-relative, with `/`.
    pub path: String,
    /// It matches the folder's ignore patterns, so it stays on this device.
    pub ignored: bool,
}

/// A file about to be copied in.
struct Incoming {
    /// Folder-relative directory, "" for the top.
    dir: String,
    name: String,
    from: Origin,
}

enum Origin {
    Open(File),
    /// Opened when its turn comes: a dropped folder may hold more files
    /// than a process can have open.
    At(PathBuf),
}

/// Names tried after the picked one: `photo (2).jpg` up to this number.
const MAX_COPY_NUMBER: u32 = 999;
const CHUNK: usize = 1 << 20;

impl App {
    /// Copy `files` into directory `dir` ("" for the top) of `folder`, then
    /// scan, so they sync at once. A name that is taken gets a number; no
    /// file is ever replaced. Refused, with nothing written, for a Receive
    /// only folder and a missing one (rule 6).
    pub fn add_files(&self, folder: &str, dir: &str, files: Vec<Source>) -> Result<Vec<Added>> {
        let dir = checked_dir(dir)?;
        let mut incoming = Vec::with_capacity(files.len());
        for s in files {
            incoming.push(Incoming {
                dir: dir.clone(),
                name: portable_name(&s.name)?,
                from: Origin::Open(s.file),
            });
        }
        self.with_engine(folder, Box::new(move |e| add(e, incoming)))
    }

    /// [`App::add_files`] for paths on this device, as dropped on the app
    /// (D46). A directory is copied with everything in it, except links and
    /// what another Syncmax folder keeps in `.syncmax`.
    pub fn add_paths(&self, folder: &str, dir: &str, paths: &[PathBuf]) -> Result<Vec<Added>> {
        let dir = checked_dir(dir)?;
        let root = self
            .home
            .load()?
            .folders
            .into_iter()
            .find(|f| f.id == folder)
            .ok_or_else(|| Error::State("this folder no longer syncs here".into()))?
            .path;
        let mut incoming = Vec::new();
        for path in paths {
            if path.is_dir() && holds(path, &root) {
                return Err(Error::State(format!(
                    "{} holds this synced folder, so it cannot go into it.",
                    path.display()
                )));
            }
            gather(path, &dir, &mut incoming)
                .map_err(|(at, e)| Error::State(format!("Could not read {}: {e}", at.display())))?;
        }
        self.with_engine(folder, Box::new(move |e| add(e, incoming)))
    }
}

fn checked_dir(dir: &str) -> Result<String> {
    let dir = dir.trim_matches('/').to_string();
    if !dir.is_empty() {
        check_safe(&dir).map_err(|p| Error::State(format!("{dir}: {p}")))?;
    }
    Ok(dir)
}

/// Whether `root` is `dir` or somewhere inside it.
fn holds(dir: &Path, root: &Path) -> bool {
    matches!((dir.canonicalize(), root.canonicalize()), (Ok(d), Ok(r)) if r.starts_with(&d))
}

/// List `path`, and all files in it if it is a directory, to go into `dir`.
fn gather(
    path: &Path,
    dir: &str,
    out: &mut Vec<Incoming>,
) -> std::result::Result<(), (PathBuf, String)> {
    let fail = |e: String| (path.to_path_buf(), e);
    let raw = path
        .file_name()
        .ok_or_else(|| fail("a whole drive cannot be added".into()))?
        .to_string_lossy();
    let name = portable_name(&raw).map_err(|e| fail(e.to_string()))?;
    if !path.metadata().map_err(|e| fail(e.to_string()))?.is_dir() {
        out.push(Incoming {
            dir: dir.to_string(),
            name,
            from: Origin::At(path.to_path_buf()),
        });
        return Ok(());
    }
    let into = join(dir, &name);
    let mut inside = std::fs::read_dir(path)
        .and_then(|entries| entries.collect::<io::Result<Vec<_>>>())
        .map_err(|e| fail(e.to_string()))?;
    inside.sort_by_key(|e| e.file_name());
    for entry in inside {
        // A link could lead back up, and sync does not follow links either.
        let link = entry
            .file_type()
            .map_err(|e| fail(e.to_string()))?
            .is_symlink();
        if !link && !entry.file_name().eq_ignore_ascii_case(".syncmax") {
            gather(&entry.path(), &into, out)?;
        }
    }
    Ok(())
}

fn add(e: &mut Engine<FolderFs>, files: Vec<Incoming>) -> EngineResult<Vec<Added>> {
    if matches!(e.direction(), Direction::ReceiveOnly { .. }) {
        return Err(EngineError::Refused(
            "This folder is Receive only on this device, so files added here would not \
             be sent. Change it in the folder's settings first."
                .into(),
        ));
    }
    let marker = e.config().folder.to_string();
    let present = match e.fs().marker_matches(&marker) {
        Ok(ok) => ok,
        Err(err) if err.kind() == io::ErrorKind::NotFound => false,
        Err(err) => return Err(err.into()),
    };
    if !present {
        return Err(EngineError::Refused(
            "The folder is missing on this device, so nothing was added.".into(),
        ));
    }
    let mut added = Vec::new();
    let mut failed = None;
    for Incoming { dir, name, from } in files {
        let file = match from {
            Origin::Open(file) => Ok(file),
            Origin::At(path) => File::open(&path)
                .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display()))),
        };
        match file.and_then(|file| copy_in(e, &dir, &name, file)) {
            Ok(path) => {
                let ignored = e.ignores().is_ignored(&path);
                added.push(Added { path, ignored });
            }
            Err(err) => {
                failed = Some(err);
                break;
            }
        }
    }
    // Scan even after a failure, so the files already added sync.
    e.scan(now())?;
    match failed {
        Some(err) => Err(err.into()),
        None => Ok(added),
    }
}

/// Copy one file in; returns the path it got.
fn copy_in(e: &Engine<FolderFs>, dir: &str, name: &str, mut src: File) -> io::Result<String> {
    let fs = e.fs();
    let mtime = src
        .metadata()?
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or_else(now, |d| d.as_nanos() as i64);
    let (temp, mut out) = fs.create_temp()?;
    let placed = (|| {
        let mut buf = vec![0u8; CHUNK];
        let mut at = 0u64;
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_at(at, &buf[..n])?;
            at += n as u64;
        }
        out.sync()?;
        drop(out);
        let path = place(e, &temp, dir, name)?;
        fs.set_mtime(&path, mtime)?;
        Ok(path)
    })();
    if placed.is_err() {
        // Still in the temp area unless the move happened; clear_tmp at
        // the next start removes it if this fails too.
        if let Err(e) = fs.remove_owned(&temp)
            && e.kind() != io::ErrorKind::NotFound
        {
            syncmax_types::log!("could not remove a temp file", "{temp}: {e}");
        }
    }
    placed
}

/// Move `temp` to the first free name: `name`, then `stem (2).ext`, ...
/// The name of a file removed from this device only (D47) is taken too: a
/// file there would replace it on the other devices.
fn place(e: &Engine<FolderFs>, temp: &str, dir: &str, name: &str) -> io::Result<String> {
    for n in 1..=MAX_COPY_NUMBER {
        let path = join(dir, &numbered(name, n));
        if away(e, &path).map_err(io::Error::other)? {
            continue;
        }
        match e.fs().rename_noreplace(temp, &path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("{MAX_COPY_NUMBER} files named like {name} are already here"),
    ))
}

/// Whether `path`, in any case of its letters, is a file that was removed
/// from this device only.
fn away(e: &Engine<FolderFs>, path: &str) -> syncmax_index::Result<bool> {
    let ix = e.index();
    for p in [Some(path.to_string()), ix.case_twin(path)?]
        .into_iter()
        .flatten()
    {
        if ix
            .get_file(&p)?
            .is_some_and(|r| !r.entry.deleted && !r.here())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// `name` itself for 1, else the number before the extension:
/// `photo (2).jpg`, `README (2)`, `.env (2)`.
fn numbered(name: &str, n: u32) -> String {
    if n == 1 {
        return name.to_string();
    }
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{} ({n}){}", &name[..i], &name[i..]),
        _ => format!("{name} ({n})"),
    }
}

/// A name every device can store: characters Windows refuses become `_`,
/// and a trailing dot or space goes, as Windows drops them anyway. A name
/// still not storable (`CON.txt`, `.syncmax`) is refused, not renamed.
fn portable_name(raw: &str) -> Result<String> {
    let name: String = raw
        .chars()
        .map(|c| {
            if (c as u32) < 32 || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim_end_matches(['.', ' ']).to_string();
    check_safe(&name)
        .and_then(|()| check_windows(&name))
        .map_err(|p| Error::State(format!("Cannot add {raw:?}: {p}.")))?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_go_before_the_extension() {
        assert_eq!(numbered("photo.jpg", 1), "photo.jpg");
        assert_eq!(numbered("photo.jpg", 2), "photo (2).jpg");
        assert_eq!(numbered("a.tar.gz", 3), "a.tar (3).gz");
        assert_eq!(numbered("README", 2), "README (2)");
        assert_eq!(numbered(".env", 2), ".env (2)");
    }

    #[test]
    fn names_are_made_portable_or_refused() {
        assert_eq!(portable_name("re:port?.txt").unwrap(), "re_port_.txt");
        assert_eq!(portable_name("a/b\\c.txt").unwrap(), "a_b_c.txt");
        assert_eq!(portable_name("tab\there").unwrap(), "tab_here");
        assert_eq!(portable_name("trailing. ").unwrap(), "trailing");
        for bad in ["", "...", "CON.txt", "lpt1", ".syncmax", ".."] {
            assert!(portable_name(bad).is_err(), "{bad:?} was accepted");
        }
    }
}
