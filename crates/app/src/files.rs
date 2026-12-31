//! One directory of a folder as the index knows it, or the files under it
//! that match a search, a page at a time, for the app's files list (D24,
//! D39). Reading only: nothing here changes a file.

use std::collections::HashSet;
use std::io::Read;

use serde::{Deserialize, Serialize};
use syncmax_daemon::engine::Engine;
use syncmax_daemon::folder::FolderFs;
use syncmax_index::{FileBrief, FileRow, NeedRow, Presence};

use crate::{App, Error, Result};

/// The most items one page may hold, whatever the caller asks for.
pub const MAX_PAGE: usize = 1000;

/// A file or subdirectory in a files list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileItem {
    pub name: String,
    /// Folder-relative, with `/`.
    pub path: String,
    pub is_dir: bool,
    /// A directory without a file in it: only this device has it (D52).
    pub empty: bool,
    /// Zero for a directory.
    pub size: u64,
    /// When it was last changed, nanoseconds since 1970; 0 for a directory.
    pub mtime: i64,
    /// The bytes are on this device. False for a new file on its way here
    /// (D45), and for one removed from this device.
    pub local: bool,
    /// The user removed it from this device only (D47). For a directory:
    /// something in it was.
    pub removed: bool,
    /// How much of the version on its way is here, in percent; None while
    /// it is not being fetched.
    pub percent: Option<u8>,
    /// The device that made this version; None for a directory.
    pub made_on: Option<String>,
    /// That device is this one.
    pub made_here: bool,
    pub not_sent: bool,
    /// A different version from this peer waits to be applied here.
    pub incoming_from: Option<String>,
    /// That waiting version deletes the file.
    pub incoming_deleted: bool,
}

/// A subdirectory in the folder tree (D55).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirItem {
    pub name: String,
    /// Folder-relative, with `/`.
    pub path: String,
    /// It has subdirectories of its own.
    pub has_dirs: bool,
}

/// The order of the files in a list. Subdirectories always come first, by
/// name. Names ignore case, as Explorer does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileSort {
    #[default]
    Name,
    /// Last changed first.
    Newest,
    Largest,
    /// By extension, then by name.
    Type,
}

/// Which files [`App::list_files`] lists, and in what order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileQuery {
    pub sort: FileSort,
    /// Words to look for in the files here and in every subdirectory, in
    /// any order, case ignored. Without any: just this directory's items.
    pub search: String,
}

/// A page of a files list. `next` goes back to [`App::list_files`] for the
/// page after; None means the list is complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePage {
    pub items: Vec<FileItem>,
    pub next: Option<String>,
}

/// Where an item stands in a list. The cursor holds the last item's key
/// whole, so the next page follows it even if that file changed meanwhile.
type Key = (i64, String, String, String);

fn dir_key(name: &str) -> Key {
    (0, String::new(), name.to_lowercase(), name.to_string())
}

fn file_key(sort: FileSort, number: i64, path: &str) -> Key {
    let name = base(path).to_lowercase();
    let kind = match (sort, name.rsplit_once('.')) {
        (FileSort::Type, Some((_, ext))) => ext.to_string(),
        _ => String::new(),
    };
    (number, kind, name, path.to_string())
}

/// What a file is sorted by before its name; smaller comes first.
fn number(sort: FileSort, f: &FileBrief) -> i64 {
    match sort {
        FileSort::Newest => -f.mtime,
        FileSort::Largest => -(f.size as i64),
        FileSort::Name | FileSort::Type => 0,
    }
}

/// Where a page starts. Written into `next` as `d:<directory>`, `f:` (the
/// first file) or `f:<number>:<path>`.
enum Cursor {
    Dirs(Option<String>),
    Files(Option<(i64, String)>),
}

impl Cursor {
    fn parse(s: Option<&str>) -> Result<Self> {
        let Some(s) = s else {
            return Ok(Self::Dirs(None));
        };
        let bad = || Error::State(format!("not a files list position: {s:?}"));
        match s.split_at_checked(2) {
            Some(("d:", dir)) => Ok(Self::Dirs(Some(dir.to_string()))),
            Some(("f:", "")) => Ok(Self::Files(None)),
            Some(("f:", rest)) => {
                let (n, path) = rest.split_once(':').ok_or_else(bad)?;
                let n = n.parse().map_err(|_| bad())?;
                Ok(Self::Files(Some((n, path.to_string()))))
            }
            _ => Err(bad()),
        }
    }
}

impl App {
    /// Up to `limit` items of directory `dir` ("" for the folder's top) in
    /// folder `folder`, from `cursor` (None for the first page). Reads the
    /// index, so it shows what the engine knows: a change made since the
    /// last scan shows up after the next one.
    pub fn list_files(
        &self,
        folder: &str,
        dir: &str,
        query: &FileQuery,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<FilePage> {
        let dir = relative(dir)?;
        let cursor = Cursor::parse(cursor)?;
        let limit = limit.clamp(1, MAX_PAGE);
        let sort = query.sort;
        let words: Vec<String> = query
            .search
            .to_lowercase()
            .split_whitespace()
            .map(String::from)
            .collect();
        self.look_engine(
            folder,
            Box::new(move |e| page(e, &dir, sort, &words, cursor, limit)),
        )
    }

    /// The subdirectories of each of `dirs`, in the order of a files list.
    /// None for one that is not there. All in one look at the index, so the
    /// answers fit together.
    pub fn list_dirs(&self, folder: &str, dirs: &[String]) -> Result<Vec<Vec<DirItem>>> {
        let dirs = dirs
            .iter()
            .map(|d| relative(d))
            .collect::<Result<Vec<_>>>()?;
        self.look_engine(
            folder,
            Box::new(move |e| dirs.iter().map(|d| tree_level(e, d)).collect()),
        )
    }
}

fn relative(dir: &str) -> Result<String> {
    let dir = dir.trim_matches('/');
    if dir.split('/').any(|p| p == ".." || p == ".") || dir.contains("//") {
        return Err(Error::State(format!("not a folder-relative path: {dir:?}")));
    }
    Ok(dir.to_string())
}

const GONE: &str = "this file is no longer in the folder";
const NOT_HERE: &str = "this file is not on this device; download it first";

/// What [`App::read_file`] read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileBytes {
    pub bytes: Vec<u8>,
    /// There is more of the file than `bytes`.
    pub cut: bool,
}

impl App {
    /// The first `limit` bytes of a file in folder `folder`, as it is on
    /// disk now, to show it in the app (D40). Only a file the index knows,
    /// so never one of Syncmax's own.
    pub fn read_file(&self, folder: &str, path: &str, limit: u64) -> Result<FileBytes> {
        let path = path.to_string();
        let found = self.with_engine(
            folder,
            Box::new(move |e| {
                match e.index().get_file(&path)? {
                    None => return Ok(Err(GONE)),
                    Some(r) if r.entry.deleted => return Ok(Err(GONE)),
                    Some(r) if !r.here() => return Ok(Err(NOT_HERE)),
                    Some(_) => {}
                }
                let mut bytes = Vec::new();
                let file = e.fs().open_read(&path)?;
                file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
                let cut = bytes.len() as u64 > limit;
                if cut {
                    bytes.pop();
                }
                Ok(Ok(FileBytes { bytes, cut }))
            }),
        )?;
        found.map_err(|why| Error::State(why.into()))
    }
}

/// A send-only folder takes no changes, so nothing is on its way.
fn takes(e: &Engine<FolderFs>) -> bool {
    e.direction() != crate::Direction::SendOnly
}

/// The names of all subdirectories of `dir`, and which of them are empty.
fn dirs_in(
    e: &Engine<FolderFs>,
    dir: &str,
) -> syncmax_daemon::engine::Result<(Vec<String>, HashSet<String>)> {
    let ix = e.index();
    let mut dirs = ix.list_dirs(dir, None, usize::MAX)?;
    let mut known: HashSet<String> = dirs.iter().cloned().collect();
    if takes(e) {
        let new = ix.arriving_dirs(dir)?;
        dirs.extend(new.into_iter().filter(|d| known.insert(d.clone())));
    }
    // Noted by the last scan: one may have got its first file since.
    let empty = e.empty_dirs(dir)?.into_iter();
    let empty: HashSet<String> = empty.filter(|d| !known.contains(d)).collect();
    dirs.extend(empty.iter().cloned());
    Ok((dirs, empty))
}

fn has_dirs(e: &Engine<FolderFs>, dir: &str) -> syncmax_daemon::engine::Result<bool> {
    let ix = e.index();
    Ok(!ix.list_dirs(dir, None, 1)?.is_empty()
        || (takes(e) && !ix.arriving_dirs(dir)?.is_empty())
        || !e.empty_dirs(dir)?.is_empty())
}

fn tree_level(e: &Engine<FolderFs>, dir: &str) -> syncmax_daemon::engine::Result<Vec<DirItem>> {
    let (mut names, _) = dirs_in(e, dir)?;
    names.sort_by_cached_key(|n| dir_key(n));
    names
        .into_iter()
        .map(|name| {
            let path = join(dir, &name);
            let has_dirs = has_dirs(e, &path)?;
            Ok(DirItem {
                name,
                path,
                has_dirs,
            })
        })
        .collect()
}

fn page(
    e: &Engine<FolderFs>,
    dir: &str,
    sort: FileSort,
    words: &[String],
    cursor: Cursor,
    limit: usize,
) -> syncmax_daemon::engine::Result<FilePage> {
    let ix = e.index();
    let takes = takes(e);
    let mut items = Vec::new();
    let after = match cursor {
        Cursor::Dirs(after) if words.is_empty() => {
            let (dirs, empty) = dirs_in(e, dir)?;
            let (names, more) = cut(dirs, |n| dir_key(n), after.map(|a| dir_key(&a)), limit);
            let next = more.then(|| format!("d:{}", names[names.len() - 1]));
            for name in names {
                let mut item = dir_item(dir, name);
                item.empty = empty.contains(&item.name);
                item.removed = ix.any_absent(&item.path)?;
                items.push(item);
            }
            if next.is_some() {
                return Ok(FilePage { items, next });
            }
            None
        }
        Cursor::Dirs(_) => None,
        Cursor::Files(after) => after,
    };
    let room = limit - items.len();
    if room == 0 {
        // The last directory filled the page.
        let any = !ix.list_files(dir)?.is_empty() || (takes && !ix.arriving_files(dir)?.is_empty());
        let next = any.then(|| "f:".to_string());
        return Ok(FilePage { items, next });
    }
    let matches = |path: &str| {
        let path = path.to_lowercase();
        words.iter().all(|w| path.contains(w))
    };
    let mut found = if words.is_empty() {
        ix.list_files(dir)?
    } else {
        ix.search_files(dir, matches)?
    };
    if takes {
        // Where they will stand once they are here.
        let new = if words.is_empty() {
            ix.arriving_files(dir)?
        } else {
            ix.search_arriving(dir, matches)?
        };
        found.extend(new.into_iter().filter(|f| !e.ignores().is_ignored(&f.path)));
    }
    let (files, more) = cut(
        found,
        |f| file_key(sort, number(sort, f), &f.path),
        after.map(|(n, path)| file_key(sort, n, &path)),
        room,
    );
    let next = more.then(|| {
        let last = &files[files.len() - 1];
        format!("f:{}:{}", number(sort, last), last.path)
    });
    for f in files {
        // Read on the same thread as the list, so it is still there.
        match ix.get_file(&f.path)? {
            Some(row) if !row.entry.deleted => items.push(file_item(e, row)?),
            _ => items.extend(ix.get_need(&f.path)?.map(|n| arriving_item(e, n))),
        }
    }
    Ok(FilePage { items, next })
}

/// The first `n` of `all` past `after` in key order, and whether more
/// follow. Only those are sorted: the rest may be a million.
fn cut<T>(all: Vec<T>, key: impl Fn(&T) -> Key, after: Option<Key>, n: usize) -> (Vec<T>, bool) {
    let mut keyed: Vec<(Key, T)> = all
        .into_iter()
        .map(|t| (key(&t), t))
        .filter(|(k, _)| after.as_ref().is_none_or(|a| k > a))
        .collect();
    let more = keyed.len() > n;
    if more {
        keyed.select_nth_unstable_by(n, |a, b| a.0.cmp(&b.0));
        keyed.truncate(n);
    }
    keyed.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    (keyed.into_iter().map(|(_, t)| t).collect(), more)
}

pub(crate) fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn dir_item(dir: &str, name: String) -> FileItem {
    FileItem {
        path: join(dir, &name),
        name,
        is_dir: true,
        empty: false,
        size: 0,
        mtime: 0,
        local: true,
        removed: false,
        percent: None,
        made_on: None,
        made_here: false,
        not_sent: false,
        incoming_from: None,
        incoming_deleted: false,
    }
}

fn file_item(e: &Engine<FolderFs>, row: FileRow) -> syncmax_daemon::engine::Result<FileItem> {
    // A send-only folder skips changes; an ignored path never takes one.
    let skip =
        e.direction() == crate::Direction::SendOnly || e.ignores().is_ignored(&row.entry.path);
    let need = if skip {
        None
    } else {
        e.index().get_need(&row.entry.path)?.filter(|n| {
            !(n.entry.deleted
                && e.direction() == crate::Direction::ReceiveOnly { keep_deleted: true })
                && n.entry.version.dominates_or_equals(&row.entry.version)
        })
    };
    let me = e.config().device;
    let local = row.here();
    let removed = row.presence == Presence::Removed;
    // Its own version, removed here and wanted again, names this device.
    let from = need.as_ref().filter(|n| n.peer != me);
    let en = row.entry;
    Ok(FileItem {
        name: base(&en.path).to_string(),
        size: en.size,
        mtime: en.mtime,
        local,
        removed,
        percent: need.as_ref().and_then(|_| e.fetched_percent(&en.path)),
        made_on: Some(e.device_name(&en.origin)),
        made_here: en.origin == me,
        not_sent: row.private,
        incoming_from: from.map(|n| e.device_name(&n.peer)),
        incoming_deleted: need.is_some_and(|n| n.entry.deleted),
        is_dir: false,
        empty: false,
        path: en.path,
    })
}

/// A new file this device does not have yet (D45).
fn arriving_item(e: &Engine<FolderFs>, need: NeedRow) -> FileItem {
    let en = need.entry;
    FileItem {
        name: base(&en.path).to_string(),
        size: en.size,
        mtime: en.mtime,
        local: false,
        removed: false,
        percent: e.fetched_percent(&en.path),
        made_on: Some(e.device_name(&en.origin)),
        made_here: false,
        not_sent: false,
        incoming_from: Some(e.device_name(&need.peer)),
        incoming_deleted: false,
        is_dir: false,
        empty: false,
        path: en.path,
    }
}
