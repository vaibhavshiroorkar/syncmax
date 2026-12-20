//! One directory of a folder as the index knows it, a page at a time, for
//! the app's files list (D24). Subdirectories come first, then files, each
//! in the index's path order. Reading only: nothing here changes a file.

use syncmax_daemon::engine::Engine;
use syncmax_daemon::folder::FolderFs;
use syncmax_index::FileRow;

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
    /// Zero for a directory.
    pub size: u64,
    /// When it was last changed, nanoseconds since 1970; 0 for a directory.
    pub mtime: i64,
    /// The bytes are on this device. Always true for a file until download
    /// on demand (M6) lists files kept elsewhere; then the UI offers to
    /// fetch the ones that are not.
    pub local: bool,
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

/// A page of a files list. `next` goes back to [`App::list_files`] for the
/// page after; None means the list is complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePage {
    pub items: Vec<FileItem>,
    pub next: Option<String>,
}

/// Where a page starts: after a subdirectory, or after a file (None: at
/// the first file). Written into `next` as `d:<name>` or `f:<name>`.
enum Cursor {
    Dirs(Option<String>),
    Files(Option<String>),
}

impl Cursor {
    fn parse(s: Option<&str>) -> Result<Self> {
        let Some(s) = s else {
            return Ok(Self::Dirs(None));
        };
        let after = |rest: &str| (!rest.is_empty()).then(|| rest.to_string());
        match s.split_at_checked(2) {
            Some(("d:", rest)) => Ok(Self::Dirs(after(rest))),
            Some(("f:", rest)) => Ok(Self::Files(after(rest))),
            _ => Err(Error::State(format!("not a files list position: {s:?}"))),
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
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<FilePage> {
        let dir = dir.trim_matches('/').to_string();
        if dir.split('/').any(|p| p == ".." || p == ".") || dir.contains("//") {
            return Err(Error::State(format!("not a folder-relative path: {dir:?}")));
        }
        let cursor = Cursor::parse(cursor)?;
        let limit = limit.clamp(1, MAX_PAGE);
        self.with_engine(folder, Box::new(move |e| page(e, &dir, cursor, limit)))
    }
}

fn page(
    e: &Engine<FolderFs>,
    dir: &str,
    cursor: Cursor,
    limit: usize,
) -> syncmax_daemon::engine::Result<FilePage> {
    let ix = e.index();
    let join = |name: &str| {
        if dir.is_empty() {
            name.to_string()
        } else {
            format!("{dir}/{name}")
        }
    };
    let mut items = Vec::new();
    let files_after = match cursor {
        Cursor::Dirs(after) => {
            // One more than asked, to know whether a page follows.
            let mut names = ix.list_dirs(dir, after.as_deref(), limit + 1)?;
            if names.len() > limit {
                names.truncate(limit);
                let next = format!("d:{}", names[limit - 1]);
                items.extend(names.into_iter().map(|n| dir_item(join(&n), n)));
                return Ok(FilePage {
                    items,
                    next: Some(next),
                });
            }
            items.extend(names.into_iter().map(|n| dir_item(join(&n), n)));
            None
        }
        Cursor::Files(after) => after,
    };
    let room = limit - items.len();
    let mut rows = ix.list_files(dir, files_after.as_deref(), room + 1)?;
    let more = rows.len() > room;
    rows.truncate(room);
    let next = more.then(|| {
        let last = rows.last().map_or("", |r| base(&r.entry.path));
        format!("f:{last}")
    });
    for row in rows {
        items.push(file_item(e, row)?);
    }
    Ok(FilePage { items, next })
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn dir_item(path: String, name: String) -> FileItem {
    FileItem {
        name,
        path,
        is_dir: true,
        size: 0,
        mtime: 0,
        local: true,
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
    let en = row.entry;
    Ok(FileItem {
        name: base(&en.path).to_string(),
        size: en.size,
        mtime: en.mtime,
        local: true,
        made_on: Some(e.device_name(&en.origin)),
        made_here: en.origin == me,
        not_sent: row.private,
        incoming_from: need.as_ref().map(|n| e.device_name(&n.peer)),
        incoming_deleted: need.is_some_and(|n| n.entry.deleted),
        is_dir: false,
        path: en.path,
    })
}
