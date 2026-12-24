//! Add files to a folder from the app (D34). Each copy takes the path a
//! synced file takes: a temp file under `.syncmax/tmp`, made durable, then
//! moved into place without replacing anything (rule 1). The copy runs on
//! the folder's own thread, so it never races a scan or a transfer.

use std::fs::File;
use std::io::{self, Read};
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

/// Names tried after the picked one: `photo (2).jpg` up to this number.
const MAX_COPY_NUMBER: u32 = 999;
const CHUNK: usize = 1 << 20;

impl App {
    /// Copy `files` into directory `dir` ("" for the top) of `folder`, then
    /// scan, so they sync at once. A name that is taken gets a number; no
    /// file is ever replaced. Refused, with nothing written, for a Receive
    /// only folder and a missing one (rule 6).
    pub fn add_files(&self, folder: &str, dir: &str, files: Vec<Source>) -> Result<Vec<Added>> {
        let dir = dir.trim_matches('/').to_string();
        if !dir.is_empty() {
            check_safe(&dir).map_err(|p| Error::State(format!("{dir}: {p}")))?;
        }
        let mut named = Vec::with_capacity(files.len());
        for s in files {
            named.push((portable_name(&s.name)?, s.file));
        }
        self.with_engine(folder, Box::new(move |e| add(e, &dir, named)))
    }
}

fn add(
    e: &mut Engine<FolderFs>,
    dir: &str,
    files: Vec<(String, File)>,
) -> EngineResult<Vec<Added>> {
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
    for (name, file) in files {
        match copy_in(e.fs(), dir, &name, file) {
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
fn copy_in(fs: &FolderFs, dir: &str, name: &str, mut src: File) -> io::Result<String> {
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
        let path = place(fs, &temp, dir, name)?;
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
fn place(fs: &FolderFs, temp: &str, dir: &str, name: &str) -> io::Result<String> {
    for n in 1..=MAX_COPY_NUMBER {
        let path = join(dir, &numbered(name, n));
        match fs.rename_noreplace(temp, &path) {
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
