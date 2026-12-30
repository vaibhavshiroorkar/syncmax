//! The real file system, rooted at one folder.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rand::Rng;
use syncmax_types::Mtime;

use crate::{
    FileMeta, Fs, MARKER, META_DIR, PlaceCheck, Placed, Placement, ReadSeek, TMP_DIR, TempFile,
    check_rel, is_owned, place_one, place_synced, refuse,
};

/// Threads that place temp files at once. Here 4 placed 2,000 small files
/// 2.6 to 3.8 times faster than 1, and 8 no faster than 4 (2026-12-16).
const PLACE_THREADS: usize = 4;

pub struct StdFs {
    root: PathBuf,
}

impl StdFs {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Absolute path for a folder-relative one. Every path goes through
    /// here, so an unsafe one can never reach the OS.
    fn abs(&self, rel: &str) -> io::Result<PathBuf> {
        check_rel(rel)?;
        if cfg!(windows) && rel.contains(['\\', ':']) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{rel}: separator or stream character"),
            ));
        }
        let mut out = self.root.clone();
        out.extend(rel.split('/'));
        Ok(out)
    }

    fn walk_dir(
        &self,
        dir: &Path,
        rel: &str,
        skip: &mut dyn FnMut(&str) -> bool,
        visit: &mut dyn FnMut(FileMeta),
    ) -> io::Result<()> {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let name = item.file_name();
            let Some(name) = name.to_str() else {
                // Not valid Unicode: cannot be named on the wire. Skip it
                // loudly rather than mangle it.
                syncmax_types::log!("skipping a non-Unicode name", "in {}", dir.display());
                continue;
            };
            let child = if rel.is_empty() {
                name.to_string()
            } else {
                format!("{rel}/{name}")
            };
            if child == META_DIR {
                continue;
            }
            let kind = item.file_type()?;
            if kind.is_dir() {
                if !skip(&child) {
                    self.walk_dir(&item.path(), &child, skip, visit)?;
                }
            } else if kind.is_file() {
                let md = item.metadata()?;
                visit(FileMeta {
                    path: child,
                    size: md.len(),
                    mtime: to_mtime(md.modified()?),
                });
            }
            // Symlinks are not synced in M2 (plan non-goal).
        }
        Ok(())
    }
}

pub(crate) fn to_mtime(t: SystemTime) -> Mtime {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i64,
        Err(e) => -(e.duration().as_nanos() as i64),
    }
}

fn from_mtime(m: Mtime) -> SystemTime {
    if m >= 0 {
        UNIX_EPOCH + Duration::from_nanos(m as u64)
    } else {
        UNIX_EPOCH - Duration::from_nanos(m.unsigned_abs())
    }
}

/// Fails if another program holds the file open so that it cannot be
/// removed. Found out before the hard link of a move is made: with such a
/// file the link works and the unlink after it does not, and then the new
/// link cannot be removed either.
#[cfg(windows)]
fn can_go(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    OpenOptions::new().access_mode(DELETE).open(path).map(drop)
}

#[cfg(not(windows))]
fn can_go(_: &Path) -> io::Result<()> {
    Ok(())
}

/// How often a directory move is tried. Windows refuses it while any file
/// inside is open, and a virus scanner or a preview holds one briefly.
const MOVE_TRIES: u32 = 5;
const MOVE_WAIT: Duration = Duration::from_millis(100);

struct StdTemp(File);

/// A placement on its way to a worker thread. Unlike `Placement`, which
/// boxes any `TempFile`, it is `Send`.
struct LaneItem {
    i: usize,
    file: StdTemp,
    temp: String,
    to: String,
    mtime: Mtime,
}

impl TempFile for StdTemp {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.0.seek(SeekFrom::Start(offset))?;
        self.0.write_all(data)
    }

    fn sync(&mut self) -> io::Result<()> {
        self.0.sync_all()
    }
}

impl Fs for StdFs {
    fn marker_matches(&self, expected: &str) -> io::Result<bool> {
        match fs::read_to_string(self.abs(MARKER)?) {
            Ok(text) => Ok(text.trim() == expected),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn write_marker(&self, text: &str) -> io::Result<()> {
        let path = self.abs(MARKER)?;
        fs::create_dir_all(path.parent().expect("marker has a parent"))?;
        let mut f = File::create(&path)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()
    }

    fn walk(&self, visit: &mut dyn FnMut(FileMeta)) -> io::Result<()> {
        self.walk_dir(&self.root, "", &mut |_| false, visit)
    }

    fn walk_except(
        &self,
        skip: &mut dyn FnMut(&str) -> bool,
        visit: &mut dyn FnMut(FileMeta),
    ) -> io::Result<()> {
        self.walk_dir(&self.root, "", skip, visit)
    }

    fn stat(&self, path: &str) -> io::Result<Option<FileMeta>> {
        match fs::metadata(self.abs(path)?) {
            Ok(md) if md.is_file() => Ok(Some(FileMeta {
                path: path.to_string(),
                size: md.len(),
                mtime: to_mtime(md.modified()?),
            })),
            Ok(_) => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn open_read(&self, path: &str) -> io::Result<Box<dyn ReadSeek>> {
        Ok(Box::new(io::BufReader::with_capacity(
            256 * 1024,
            File::open(self.abs(path)?)?,
        )))
    }

    fn create_temp(&self) -> io::Result<(String, Box<dyn TempFile>)> {
        fs::create_dir_all(self.abs(TMP_DIR)?)?;
        let name = format!("{TMP_DIR}/{:016x}.tmp", rand::rng().random::<u64>());
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.abs(&name)?)?;
        Ok((name, Box::new(StdTemp(file))))
    }

    fn rename_noreplace(&self, from: &str, to: &str) -> io::Result<()> {
        let (src, dst) = (self.abs(from)?, self.abs(to)?);
        if !crate::is_owned(from) {
            can_go(&src)?;
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        // std::fs::rename replaces an existing target. A hard link fails if
        // the target exists, atomically, so link then unlink never replaces.
        match fs::hard_link(&src, &dst) {
            Ok(()) => fs::remove_file(&src),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
            Err(e) => {
                // File systems without hard links (FAT, exFAT). Check, then
                // rename: a file created in between could be replaced, so log.
                syncmax_types::log!("hard link failed; falling back to check and rename", "{e}");
                if dst.exists() {
                    return Err(io::Error::new(io::ErrorKind::AlreadyExists, to.to_string()));
                }
                fs::rename(&src, &dst)
            }
        }
    }

    fn set_mtime(&self, path: &str, mtime: Mtime) -> io::Result<()> {
        OpenOptions::new()
            .write(true)
            .open(self.abs(path)?)?
            .set_modified(from_mtime(mtime))
    }

    /// Each file by rule 1 as in [`place_one`], several at once: on Windows
    /// each file costs milliseconds of system calls, mostly waiting.
    fn place_temps(&self, items: Vec<Placement>, check: &PlaceCheck) -> Vec<io::Result<Placed>> {
        let threads = PLACE_THREADS.min(items.len());
        if threads <= 1 {
            return items
                .into_iter()
                .enumerate()
                .map(|(i, p)| place_one(self, i, p, check))
                .collect();
        }
        let mut out: Vec<Option<io::Result<Placed>>> = (0..items.len()).map(|_| None).collect();
        let mut lanes: Vec<Vec<LaneItem>> = (0..threads).map(|_| Vec::new()).collect();
        for (i, p) in items.into_iter().enumerate() {
            let file: Box<dyn std::any::Any> = p.file;
            match file.downcast::<StdTemp>() {
                Ok(f) => lanes[i % threads].push(LaneItem {
                    i,
                    file: *f,
                    temp: p.temp,
                    to: p.to,
                    mtime: p.mtime,
                }),
                Err(_) => {
                    out[i] = Some(Err(io::Error::other(format!(
                        "{}: temp file from another file system",
                        p.temp
                    ))));
                }
            }
        }
        std::thread::scope(|s| {
            let workers: Vec<_> = lanes
                .into_iter()
                .map(|lane| {
                    s.spawn(move || {
                        lane.into_iter()
                            .map(|it| {
                                let synced = it.file.0.sync_all();
                                drop(it.file);
                                let r = synced.and_then(|()| {
                                    place_synced(self, it.i, &it.temp, &it.to, it.mtime, check)
                                });
                                (it.i, r)
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for w in workers {
                for (i, r) in w.join().expect("placement thread panicked") {
                    out[i] = Some(r);
                }
            }
        });
        out.into_iter()
            .map(|r| r.expect("every placement has a result"))
            .collect()
    }

    fn remove_owned(&self, path: &str) -> io::Result<()> {
        if !is_owned(path) {
            return Err(refuse(path));
        }
        fs::remove_file(self.abs(path)?)
    }

    fn clear_tmp(&self) -> io::Result<()> {
        match fs::remove_dir_all(self.abs(TMP_DIR)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn prune_empty_dirs(&self, path: &str) -> io::Result<()> {
        let mut rel = path;
        while let Some((parent, _)) = rel.rsplit_once('/') {
            match fs::remove_dir(self.abs(parent)?) {
                Ok(()) => rel = parent,
                // Not empty, or already gone: stop.
                Err(_) => break,
            }
        }
        Ok(())
    }

    fn is_dir(&self, path: &str) -> io::Result<bool> {
        match fs::metadata(self.abs(path)?) {
            Ok(md) => Ok(md.is_dir()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn make_dir(&self, path: &str) -> io::Result<()> {
        let dir = self.abs(path)?;
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir(dir)
    }

    fn remove_empty_dir(&self, path: &str) -> io::Result<bool> {
        match fs::remove_dir(self.abs(path)?) {
            Ok(()) => Ok(true),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::DirectoryNotEmpty
                        | io::ErrorKind::NotADirectory
                ) =>
            {
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    fn move_dir_noreplace(&self, from: &str, to: &str) -> io::Result<()> {
        let (src, dst) = (self.abs(from)?, self.abs(to)?);
        if !self.is_dir(from)? {
            return Err(io::Error::new(io::ErrorKind::NotFound, from.to_string()));
        }
        // No system call here refuses to replace, but none can lose a file
        // either: a directory never takes the place of one with files in it.
        match fs::symlink_metadata(&dst) {
            Ok(_) => return Err(io::Error::new(io::ErrorKind::AlreadyExists, to.to_string())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        for _ in 1..MOVE_TRIES {
            match fs::rename(&src, &dst) {
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    std::thread::sleep(MOVE_WAIT);
                }
                done => return done,
            }
        }
        fs::rename(&src, &dst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn setup() -> (tempfile::TempDir, StdFs) {
        let dir = tempfile::tempdir().unwrap();
        let fs = StdFs::new(dir.path());
        (dir, fs)
    }

    fn write_user(fs: &StdFs, rel: &str, data: &[u8]) {
        let p = fs.abs(rel).unwrap();
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    }

    /// Word and others open a file so that it can be read but not removed.
    #[cfg(windows)]
    fn hold(fs: &StdFs, rel: &str) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ: u32 = 1;
        let mut o = OpenOptions::new();
        o.read(true).share_mode(SHARE_READ);
        o.open(fs.abs(rel).unwrap()).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_file_open_elsewhere_is_not_left_in_two_places() {
        let (_d, fs) = setup();
        write_user(&fs, "report.doc", b"open");
        let held = hold(&fs, "report.doc");
        assert!(fs.rename_noreplace("report.doc", "new.doc").is_err());
        assert!(fs.stat("new.doc").unwrap().is_none(), "a copy was left");
        drop(held);
        fs.rename_noreplace("report.doc", "new.doc").unwrap();
        assert!(fs.stat("report.doc").unwrap().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_with_an_open_file_stays_whole_or_moves_later() {
        let (_d, fs) = setup();
        write_user(&fs, "trip/a.txt", b"a");
        write_user(&fs, "trip/b.txt", b"b");
        let held = hold(&fs, "trip/b.txt");
        assert!(fs.move_dir_noreplace("trip", "goa").is_err());
        assert!(!fs.is_dir("goa").unwrap());
        assert!(fs.stat("trip/a.txt").unwrap().is_some());
        // Let go of while the move waits.
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(MOVE_WAIT);
            drop(held);
        });
        fs.move_dir_noreplace("trip", "goa").unwrap();
        letting_go.join().unwrap();
        assert!(fs.stat("goa/b.txt").unwrap().is_some());
    }

    #[test]
    fn temp_then_rename_without_replacing() {
        let (_d, fs) = setup();
        let (tmp, mut f) = fs.create_temp().unwrap();
        f.write_at(3, b"def").unwrap();
        f.write_at(0, b"abc").unwrap();
        f.sync().unwrap();
        drop(f);
        write_user(&fs, "x/target", b"old");
        let err = fs.rename_noreplace(&tmp, "x/target").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        fs.rename_noreplace(&tmp, "x/new").unwrap();
        let mut got = String::new();
        fs.open_read("x/new")
            .unwrap()
            .read_to_string(&mut got)
            .unwrap();
        assert_eq!(got, "abcdef");
        assert_eq!(fs::read(fs.abs("x/target").unwrap()).unwrap(), b"old");
    }

    #[test]
    fn walk_skips_meta_and_sees_nested_files() {
        let (_d, fs) = setup();
        write_user(&fs, "a/b/c.txt", b"1");
        write_user(&fs, "top", b"22");
        fs.write_marker("id").unwrap();
        let mut seen = Vec::new();
        fs.walk(&mut |m| seen.push((m.path, m.size))).unwrap();
        seen.sort();
        assert_eq!(seen, [("a/b/c.txt".into(), 1), ("top".into(), 2)]);
        assert!(fs.marker_matches("id").unwrap());
        assert!(!fs.marker_matches("other").unwrap());
    }

    #[test]
    fn refuses_unsafe_and_user_removals() {
        let (_d, fs) = setup();
        write_user(&fs, "keep", b"1");
        assert!(fs.remove_owned("keep").is_err());
        assert!(fs.stat("../outside").is_err());
        assert!(fs.open_read("a/../../x").is_err());
    }

    #[test]
    fn passes_the_conformance_suite() {
        let (_d, fs) = setup();
        let passed = crate::conformance::run(&fs).unwrap();
        assert_eq!(passed.len(), crate::conformance::CHECKS.len());
    }

    #[test]
    fn mtime_round_trips_and_empty_dirs_prune() {
        let (_d, fs) = setup();
        write_user(&fs, "d1/d2/f", b"1");
        fs.set_mtime("d1/d2/f", 1_700_000_000_123_456_700).unwrap();
        assert_eq!(
            fs.stat("d1/d2/f").unwrap().unwrap().mtime,
            1_700_000_000_123_456_700
        );
        fs.rename_noreplace("d1/d2/f", ".syncmax/history/f")
            .unwrap();
        fs.prune_empty_dirs("d1/d2/f").unwrap();
        assert!(!fs.abs("d1").unwrap().exists());
    }
}
