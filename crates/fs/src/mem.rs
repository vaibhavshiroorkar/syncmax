//! In-memory file system for the simulator.
//!
//! Engine calls go through the [`Fs`] trait; the simulated user acts through
//! the `user_*` methods. The two share state, so user edits can race the
//! engine. Engine calls that break a rule are recorded as [`Violation`]s.
//!
//! Crash model: [`MemFs::arm_crash`] makes the n-th engine call fail and
//! every later one too, until [`MemFs::restart`]. A restart loses the data of
//! every file written since its last fsync, like a power cut.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Cursor};
use std::rc::Rc;

use syncmax_types::Mtime;

use crate::{FileMeta, Fs, MARKER, ReadSeek, TMP_DIR, TempFile, is_owned, refuse};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    RemovedUserPath(String),
    RenamedUnsynced {
        from: String,
        to: String,
    },
    /// The engine moved, replaced or re-timed a path the device ignores.
    TouchedIgnored(String),
}

/// Paths the engine must leave alone (the device's ignored paths), set by
/// the simulator. Shared by every clone of one [`MemFs`].
#[derive(Clone)]
struct Protect(Guard);

/// Says true for a path the engine must leave alone.
pub type Guard = Rc<dyn Fn(&str) -> bool>;

impl std::fmt::Debug for Protect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Protect")
    }
}

#[derive(Debug, Clone)]
struct MemFile {
    data: Vec<u8>,
    mtime: Mtime,
    synced: bool,
}

#[derive(Debug, Default)]
struct State {
    files: BTreeMap<String, MemFile>,
    /// Directories made as such. One with files in it is implied by them.
    dirs: BTreeSet<String>,
    unplugged: bool,
    clock: Mtime,
    ops: u64,
    crash_at: Option<u64>,
    crashed: bool,
    /// The crash also panics, see [`MemFs::arm_kill`].
    kill: bool,
    next_tmp: u64,
    /// Directories another program holds open, see [`MemFs::set_busy`].
    busy: BTreeSet<String>,
    violations: Vec<Violation>,
    protect: Option<Protect>,
}

#[derive(Clone, Default)]
pub struct MemFs(Rc<RefCell<State>>);

fn not_found(path: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, path.to_string())
}

fn exists(path: &str) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, path.to_string())
}

impl State {
    /// Every engine call passes here first: counts it and applies a crash.
    fn tick(&mut self) -> io::Result<()> {
        self.ops += 1;
        if self.crash_at.is_some_and(|n| self.ops >= n) {
            self.crashed = true;
            self.crash_at = None;
            assert!(!self.kill, "simulated kill");
        }
        if self.crashed {
            return Err(io::Error::other("simulated crash"));
        }
        if self.unplugged {
            return Err(not_found("folder root"));
        }
        Ok(())
    }

    fn is_dir(&self, path: &str) -> bool {
        self.dirs.contains(path) || self.has_children(path)
    }

    fn is_in_a_file(&self, path: &str) -> bool {
        let mut above = path.match_indices('/').map(|(i, _)| &path[..i]);
        above.any(|d| self.files.contains_key(d))
    }

    fn is_empty_dir(&self, path: &str) -> bool {
        self.dirs.contains(path) && !self.has_children(path)
    }

    fn has_children(&self, dir: &str) -> bool {
        let inside = format!("{dir}/");
        let first = self.files.range(inside.clone()..).next();
        first.is_some_and(|(p, _)| p.starts_with(&inside))
            || self
                .dirs
                .range(inside.clone()..)
                .next()
                .is_some_and(|d| d.starts_with(&inside))
    }

    /// The directories `path` is in outlast it, as on a real disk.
    fn keep_parents(&mut self, path: &str) {
        if !path.starts_with(".syncmax/") {
            let above = path.match_indices('/').map(|(i, _)| &path[..i]);
            let dirs = above.filter(|d| !self.files.contains_key(*d));
            self.dirs.extend(dirs.map(String::from));
        }
    }

    /// Record a change to a protected user path.
    fn audit(&mut self, path: &str) {
        let hit =
            !path.starts_with(".syncmax/") && self.protect.as_ref().is_some_and(|p| (p.0)(path));
        if hit {
            self.violations
                .push(Violation::TouchedIgnored(path.to_string()));
        }
    }
}

impl MemFs {
    pub fn new() -> Self {
        Self::default()
    }

    /// From now on, an engine call that moves, replaces or re-times a path
    /// for which `protect` says true is a [`Violation::TouchedIgnored`].
    pub fn set_protected(&self, protect: Option<Guard>) {
        self.0.borrow_mut().protect = protect.map(Protect);
    }

    /// Time stamped on user writes, in ns.
    pub fn set_clock(&self, now: Mtime) {
        self.0.borrow_mut().clock = now;
    }

    /// Engine calls so far, so a test can say "this touched no disk".
    pub fn calls(&self) -> u64 {
        self.0.borrow().ops
    }

    /// Crash on the n-th engine call from now (1 = the next one).
    pub fn arm_crash(&self, n: u64) {
        let mut s = self.0.borrow_mut();
        s.crash_at = Some(s.ops + n.max(1));
    }

    /// Die at the n-th engine call from now: it panics, for the test to
    /// catch. After [`MemFs::arm_crash`] the engine still runs to the end
    /// of its call and can write its index; a killed program cannot.
    pub fn arm_kill(&self, n: u64) {
        self.arm_crash(n);
        self.0.borrow_mut().kill = true;
    }

    pub fn disarm_crash(&self) {
        let mut s = self.0.borrow_mut();
        s.crash_at = None;
        s.kill = false;
    }

    pub fn is_unplugged(&self) -> bool {
        self.0.borrow().unplugged
    }

    pub fn crashed(&self) -> bool {
        self.0.borrow().crashed
    }

    /// Recover from a crash: unsynced data is lost.
    pub fn restart(&self) {
        let mut s = self.0.borrow_mut();
        s.crashed = false;
        s.crash_at = None;
        s.kill = false;
        for f in s.files.values_mut() {
            if !f.synced {
                f.data.clear();
                f.synced = true;
            }
        }
    }

    /// Simulate an unplugged drive: the whole folder disappears for a while.
    pub fn set_unplugged(&self, unplugged: bool) {
        self.0.borrow_mut().unplugged = unplugged;
    }

    pub fn violations(&self) -> Vec<Violation> {
        self.0.borrow().violations.clone()
    }

    pub fn user_write(&self, path: &str, data: &[u8]) {
        let mut s = self.0.borrow_mut();
        let mtime = s.clock;
        // The user removed an empty directory of that name first.
        s.dirs.remove(path);
        s.files.insert(
            path.to_string(),
            MemFile {
                data: data.to_vec(),
                mtime,
                synced: true,
            },
        );
    }

    pub fn user_delete(&self, path: &str) -> bool {
        self.0.borrow_mut().files.remove(path).is_some()
    }

    /// Rename like a file manager: refuses to replace an existing file.
    pub fn user_rename(&self, from: &str, to: &str) -> bool {
        let mut s = self.0.borrow_mut();
        if s.files.contains_key(to) || s.is_empty_dir(to) {
            return false;
        }
        match s.files.remove(from) {
            Some(f) => {
                s.files.insert(to.to_string(), f);
                true
            }
            None => false,
        }
    }

    /// Does nothing if a file has the name.
    pub fn user_make_dir(&self, path: &str) {
        let mut s = self.0.borrow_mut();
        if !s.files.contains_key(path) && !s.is_in_a_file(path) {
            s.dirs.insert(path.to_string());
        }
    }

    /// Delete a file and leave its directory. ([`MemFs::user_delete`] takes
    /// the directory too if nothing else is in it.)
    pub fn user_delete_in_place(&self, path: &str) -> bool {
        let mut s = self.0.borrow_mut();
        s.keep_parents(path);
        s.files.remove(path).is_some()
    }

    /// Delete a directory with everything in it.
    pub fn user_remove_dir(&self, path: &str) {
        let mut s = self.0.borrow_mut();
        let inside = format!("{path}/");
        s.keep_parents(path);
        s.files.retain(|p, _| !p.starts_with(&inside));
        s.dirs.retain(|d| d != path && !d.starts_with(&inside));
    }

    /// Another program has a directory open: removing it fails.
    pub fn set_busy(&self, dir: &str, busy: bool) {
        let mut s = self.0.borrow_mut();
        if busy {
            s.busy.insert(dir.to_string());
        } else {
            s.busy.remove(dir);
        }
    }

    /// Every user directory, with files in it or not.
    pub fn user_dirs(&self) -> BTreeSet<String> {
        let s = self.0.borrow();
        let parents = s.files.keys().filter(|p| !p.starts_with(".syncmax/"));
        let parents = parents.chain(&s.dirs).flat_map(|p| {
            p.match_indices('/')
                .map(|(i, _)| p[..i].to_string())
                .collect::<Vec<_>>()
        });
        parents.chain(s.dirs.iter().cloned()).collect()
    }

    /// Directories without a file or another directory in them.
    pub fn empty_dirs(&self) -> Vec<String> {
        let s = self.0.borrow();
        let empty = |d: &&String| !s.has_children(d);
        s.dirs.iter().filter(empty).cloned().collect()
    }

    /// User files (outside `.syncmax/`): path -> bytes.
    pub fn user_files(&self) -> BTreeMap<String, Vec<u8>> {
        self.0
            .borrow()
            .files
            .iter()
            .filter(|(p, _)| !p.starts_with(".syncmax/"))
            .map(|(p, f)| (p.clone(), f.data.clone()))
            .collect()
    }

    /// Every file, Syncmax's own included.
    pub fn all_files(&self) -> BTreeMap<String, Vec<u8>> {
        let s = self.0.borrow();
        s.files
            .iter()
            .map(|(p, f)| (p.clone(), f.data.clone()))
            .collect()
    }

    pub fn mtime_of(&self, path: &str) -> Option<Mtime> {
        self.0.borrow().files.get(path).map(|f| f.mtime)
    }
}

struct MemTemp {
    fs: MemFs,
    path: String,
}

impl TempFile for MemTemp {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        let mut s = self.fs.0.borrow_mut();
        s.tick()?;
        let f = s
            .files
            .get_mut(&self.path)
            .ok_or_else(|| not_found(&self.path))?;
        let end = offset as usize + data.len();
        if f.data.len() < end {
            f.data.resize(end, 0);
        }
        f.data[offset as usize..end].copy_from_slice(data);
        f.synced = false;
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        let mut s = self.fs.0.borrow_mut();
        s.tick()?;
        let f = s
            .files
            .get_mut(&self.path)
            .ok_or_else(|| not_found(&self.path))?;
        f.synced = true;
        Ok(())
    }
}

impl Fs for MemFs {
    fn marker_matches(&self, expected: &str) -> io::Result<bool> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        Ok(s.files
            .get(MARKER)
            .is_some_and(|f| f.data == expected.as_bytes()))
    }

    fn write_marker(&self, text: &str) -> io::Result<()> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        let mtime = s.clock;
        s.files.insert(
            MARKER.to_string(),
            MemFile {
                data: text.as_bytes().to_vec(),
                mtime,
                synced: true,
            },
        );
        Ok(())
    }

    fn walk(&self, visit: &mut dyn FnMut(FileMeta)) -> io::Result<()> {
        let metas: Vec<FileMeta> = {
            let mut s = self.0.borrow_mut();
            s.tick()?;
            s.files
                .iter()
                .filter(|(p, _)| !p.starts_with(".syncmax/"))
                .map(|(p, f)| FileMeta {
                    path: p.clone(),
                    size: f.data.len() as u64,
                    mtime: f.mtime,
                })
                .collect()
        };
        metas.into_iter().for_each(visit);
        Ok(())
    }

    fn walk_except(
        &self,
        skip: &mut dyn FnMut(&str) -> bool,
        visit: &mut dyn FnMut(FileMeta),
    ) -> io::Result<()> {
        let mut skipped: BTreeMap<String, bool> = BTreeMap::new();
        // Whether `dir` or a directory it is in is left out, asking once
        // about each, from the top.
        let mut out = |dir: &str| {
            let ends = dir.match_indices('/').map(|(i, _)| i).chain([dir.len()]);
            ends.into_iter().any(|end| {
                let d = &dir[..end];
                *skipped.entry(d.to_string()).or_insert_with(|| skip(d))
            })
        };
        let dirs = self.0.borrow().dirs.clone();
        self.walk(&mut |m| {
            if !m.path.rsplit_once('/').is_some_and(|(dir, _)| out(dir)) {
                visit(m);
            }
        })?;
        for d in dirs {
            out(&d);
        }
        Ok(())
    }

    fn stat(&self, path: &str) -> io::Result<Option<FileMeta>> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        Ok(s.files.get(path).map(|f| FileMeta {
            path: path.to_string(),
            size: f.data.len() as u64,
            mtime: f.mtime,
        }))
    }

    fn open_read(&self, path: &str) -> io::Result<Box<dyn ReadSeek>> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        let f = s.files.get(path).ok_or_else(|| not_found(path))?;
        Ok(Box::new(Cursor::new(f.data.clone())))
    }

    fn create_temp(&self) -> io::Result<(String, Box<dyn TempFile>)> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        s.next_tmp += 1;
        let path = format!("{TMP_DIR}/{:08}.tmp", s.next_tmp);
        let mtime = s.clock;
        s.files.insert(
            path.clone(),
            MemFile {
                data: Vec::new(),
                mtime,
                synced: false,
            },
        );
        Ok((
            path.clone(),
            Box::new(MemTemp {
                fs: self.clone(),
                path,
            }),
        ))
    }

    fn rename_noreplace(&self, from: &str, to: &str) -> io::Result<()> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        if s.files.contains_key(to) || s.is_empty_dir(to) {
            return Err(exists(to));
        }
        let f = s.files.remove(from).ok_or_else(|| not_found(from))?;
        s.keep_parents(from);
        s.audit(from);
        s.audit(to);
        if !f.synced && !to.starts_with(".syncmax/") {
            s.violations.push(Violation::RenamedUnsynced {
                from: from.to_string(),
                to: to.to_string(),
            });
        }
        s.files.insert(to.to_string(), f);
        Ok(())
    }

    fn set_mtime(&self, path: &str, mtime: Mtime) -> io::Result<()> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        s.files.get_mut(path).ok_or_else(|| not_found(path))?.mtime = mtime;
        s.audit(path);
        Ok(())
    }

    fn remove_owned(&self, path: &str) -> io::Result<()> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        if !is_owned(path) {
            s.violations
                .push(Violation::RemovedUserPath(path.to_string()));
            return Err(refuse(path));
        }
        s.files
            .remove(path)
            .map(|_| ())
            .ok_or_else(|| not_found(path))
    }

    fn clear_tmp(&self) -> io::Result<()> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        s.files
            .retain(|p, _| !p.starts_with(concat!(".syncmax/tmp", "/")));
        Ok(())
    }

    fn is_dir(&self, path: &str) -> io::Result<bool> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        Ok(s.is_dir(path))
    }

    fn make_dir(&self, path: &str) -> io::Result<()> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        if s.is_dir(path) || s.files.contains_key(path) {
            return Err(exists(path));
        }
        if s.is_in_a_file(path) {
            return Err(io::Error::new(io::ErrorKind::NotADirectory, path));
        }
        s.dirs.insert(path.to_string());
        Ok(())
    }

    fn remove_empty_dir(&self, path: &str) -> io::Result<bool> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        if s.has_children(path) || !s.dirs.contains(path) {
            return Ok(false);
        }
        if s.busy.contains(path) {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, path));
        }
        s.keep_parents(path);
        Ok(s.dirs.remove(path))
    }

    fn move_dir_noreplace(&self, from: &str, to: &str) -> io::Result<()> {
        let mut s = self.0.borrow_mut();
        s.tick()?;
        if s.is_dir(to) || s.files.contains_key(to) {
            return Err(exists(to));
        }
        if !s.is_dir(from) {
            return Err(not_found(from));
        }
        // No audit: ignored files in a directory the user moves go along,
        // as in any file manager.
        s.keep_parents(from);
        let inside = format!("{from}/");
        let moved = |p: &str| format!("{to}{}", &p[from.len()..]);
        let files = std::mem::take(&mut s.files);
        s.files = files
            .into_iter()
            .map(|(p, f)| (if p.starts_with(&inside) { moved(&p) } else { p }, f))
            .collect();
        let dirs = std::mem::take(&mut s.dirs);
        let goes = |d: &String| d == from || d.starts_with(&inside);
        s.dirs = dirs
            .into_iter()
            .map(|d| if goes(&d) { moved(&d) } else { d })
            .collect();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn passes_the_conformance_suite_with_only_the_probed_violation() {
        let fs = MemFs::new();
        let passed = crate::conformance::run(&fs).unwrap();
        assert_eq!(passed.len(), crate::conformance::CHECKS.len());
        // The suite's one deliberate probe: removing a user file must fail.
        assert_eq!(
            fs.violations(),
            [Violation::RemovedUserPath("keep.txt".into())]
        );
    }

    #[test]
    fn crash_loses_unsynced_data_and_records_violations() {
        let fs = MemFs::new();
        let (tmp, mut f) = fs.create_temp().unwrap();
        f.write_at(0, b"abc").unwrap();
        drop(f);
        fs.rename_noreplace(&tmp, "user").unwrap();
        assert_eq!(
            fs.violations(),
            [Violation::RenamedUnsynced {
                from: tmp,
                to: "user".into()
            }]
        );
        fs.arm_crash(1);
        assert!(fs.stat("user").is_err());
        assert!(fs.crashed());
        fs.restart();
        let mut got = Vec::new();
        fs.open_read("user").unwrap().read_to_end(&mut got).unwrap();
        assert!(got.is_empty(), "unsynced bytes must be lost");
    }

    #[test]
    fn moving_a_protected_path_is_a_violation() {
        let fs = MemFs::new();
        fs.user_write("a.tmp", b"x");
        fs.user_write("b", b"y");
        fs.set_protected(Some(Rc::new(|p: &str| p.ends_with(".tmp"))));
        fs.rename_noreplace("b", "c").unwrap();
        assert!(fs.violations().is_empty());
        fs.rename_noreplace("a.tmp", ".syncmax/history/a.tmp")
            .unwrap();
        assert_eq!(fs.violations(), [Violation::TouchedIgnored("a.tmp".into())]);
    }

    #[test]
    fn removing_a_user_file_is_a_violation() {
        let fs = MemFs::new();
        fs.user_write("a", b"1");
        assert!(fs.remove_owned("a").is_err());
        assert_eq!(fs.violations(), [Violation::RemovedUserPath("a".into())]);
        assert_eq!(fs.user_files().len(), 1);
    }
}
