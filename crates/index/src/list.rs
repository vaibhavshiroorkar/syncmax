//! One directory's children, read from the `files` table for the app's
//! files list (D24, D39), and from `needs` for the files on their way (D45). Paths are flat strings, so a directory is the set of
//! paths that start with `dir/`. A folder may hold a million files (plan
//! target), so listing never reads a subdirectory's contents: on meeting a
//! path inside one, the scan jumps past it. `dir/sub/...` sorts before
//! `dir/sub0` because `/` (0x2F) comes right before `0` (0x30).
//!
//! Order is SQLite's BINARY order of the paths (UTF-8 bytes), which keeps
//! every step an index seek: `B.txt` lists before `a.txt`.

use rusqlite::{OptionalExtension, params};
use syncmax_types::marked_dir;

use crate::{Index, NOT_MARK, Result};

/// What a files list needs of a file to put it in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileBrief {
    pub path: String,
    pub size: u64,
    pub mtime: i64,
}

/// A table a list reads, and which of its rows count.
#[derive(Clone, Copy)]
struct Source {
    table: &'static str,
    live: &'static str,
}

const FILES: Source = Source {
    table: "files",
    live: "deleted = 0",
};

/// New files that will be applied here. One this device has in an older
/// version is in `files` already.
const ARRIVING: Source = Source {
    table: "needs",
    live: "deleted = 0 AND held = 0 AND NOT EXISTS \
           (SELECT 1 FROM files f WHERE f.path = needs.path AND f.deleted = 0)",
};

/// The path range of a directory's descendants: `prefix` is `dir/` (empty
/// at the folder's top), `end` the first path after them (None at the top).
struct Range {
    prefix: String,
    end: Option<String>,
}

impl Range {
    fn of(dir: &str) -> Self {
        if dir.is_empty() {
            return Self {
                prefix: String::new(),
                end: None,
            };
        }
        Self {
            prefix: format!("{dir}/"),
            end: Some(format!("{dir}0")),
        }
    }

    /// The child name a descendant path sits under, and whether that child
    /// is a directory.
    fn child<'a>(&self, path: &'a str) -> (&'a str, bool) {
        let rest = &path[self.prefix.len()..];
        match rest.find('/') {
            Some(i) => (&rest[..i], true),
            None => (rest, false),
        }
    }

    /// The first path after everything under child directory `name`.
    fn past(&self, name: &str) -> String {
        format!("{}{name}0", self.prefix)
    }
}

impl Index {
    /// Up to `limit` subdirectory names of `dir` ("" for the folder's top)
    /// that hold at least one live file, or that are live themselves (D57),
    /// after the subdirectory `after`.
    /// One index seek per subdirectory; files directly in `dir` are passed
    /// over inside the index without reading their rows.
    pub fn list_dirs(&self, dir: &str, after: Option<&str>, limit: usize) -> Result<Vec<String>> {
        self.dirs_in(FILES, dir, after, limit)
    }

    /// As [`Index::list_dirs`], of the files on their way here.
    pub fn arriving_dirs(&self, dir: &str) -> Result<Vec<String>> {
        self.dirs_in(ARRIVING, dir, None, usize::MAX)
    }

    fn dirs_in(
        &self,
        from: Source,
        dir: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<String>> {
        let r = Range::of(dir);
        let mut lo = after.map_or_else(|| r.prefix.clone(), |a| r.past(a));
        let mut out = Vec::new();
        while out.len() < limit {
            let Some(path) = self.next_in_subdir(from, &r, &lo)? else {
                break;
            };
            let name = r.child(&path).0.to_string();
            lo = r.past(&name);
            if self.has_live_under(from, &format!("{}{name}/", r.prefix), &lo)? {
                out.push(name);
            }
        }
        Ok(out)
    }

    /// The live files directly in `dir` ("" for the folder's top), in path
    /// order. The files between two subdirectories are one range read; a
    /// subdirectory's contents are never read.
    pub fn list_files(&self, dir: &str) -> Result<Vec<FileBrief>> {
        self.files_in(FILES, dir)
    }

    /// As [`Index::list_files`], of the files on their way here.
    pub fn arriving_files(&self, dir: &str) -> Result<Vec<FileBrief>> {
        self.files_in(ARRIVING, dir)
    }

    fn files_in(&self, from: Source, dir: &str) -> Result<Vec<FileBrief>> {
        let r = Range::of(dir);
        let mut lo = r.prefix.clone();
        let mut out = Vec::new();
        loop {
            // Every path before the next subdirectory's first one is a
            // file directly in `dir`.
            let sub = self.next_in_subdir(from, &r, &lo)?;
            let upper = sub.as_deref().or(r.end.as_deref());
            let mut stmt = self
                .conn()
                .prepare_cached(&files_between_sql(from, upper.is_some()))?;
            for brief in stmt.query_map(params![lo, upper], brief_row)? {
                let brief = brief?;
                if marked_dir(&brief.path).is_none() {
                    out.push(brief);
                }
            }
            match sub {
                Some(p) => lo = r.past(r.child(&p).0),
                None => return Ok(out),
            }
        }
    }

    /// The live files anywhere under `dir` whose path below `dir` passes
    /// `wanted`, in path order. Reads every path there from the path index,
    /// and the rows of the matches only.
    pub fn search_files(&self, dir: &str, wanted: impl Fn(&str) -> bool) -> Result<Vec<FileBrief>> {
        self.search_in(FILES, dir, wanted)
    }

    /// As [`Index::search_files`], of the files on their way here.
    pub fn search_arriving(
        &self,
        dir: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<Vec<FileBrief>> {
        self.search_in(ARRIVING, dir, wanted)
    }

    fn search_in(
        &self,
        from: Source,
        dir: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<Vec<FileBrief>> {
        let r = Range::of(dir);
        let mut paths = self
            .conn()
            .prepare_cached(&paths_under_sql(from, r.end.is_some()))?;
        let mut row = self.conn().prepare_cached(&brief_sql(from))?;
        let mut rows = paths.query(params![r.prefix, r.end])?;
        let mut out = Vec::new();
        while let Some(p) = rows.next()? {
            let path = p.get_ref(0)?.as_str()?;
            if marked_dir(path).is_none() && wanted(&path[r.prefix.len()..]) {
                out.extend(row.query_row([path], brief_row).optional()?);
            }
        }
        Ok(out)
    }

    /// The first path at or after `lo` that lies in a subdirectory of the
    /// range. Reads only the path index (it covers the query).
    fn next_in_subdir(&self, source: Source, r: &Range, lo: &str) -> Result<Option<String>> {
        // substr counts characters, so the offset is the prefix's length
        // in characters, not bytes.
        let from = r.prefix.chars().count() as i64 + 1;
        self.conn()
            .prepare_cached(&next_in_subdir_sql(source, r.end.is_some()))?
            .query_row(params![lo, r.end, from], |row| row.get(0))
            .optional()
    }

    /// Whether anything live is in `dir`, or `dir` is itself live (D57).
    pub fn any_live_in(&self, dir: &str) -> Result<bool> {
        self.has_live_under(FILES, &format!("{dir}/"), &format!("{dir}0"))
    }

    /// Whether a live file is anywhere in `dir`, or on its way there if
    /// `arriving`. Folders do not count.
    pub fn any_file_in(&self, dir: &str, arriving: bool) -> Result<bool> {
        for from in [FILES, ARRIVING] {
            if from.table == ARRIVING.table && !arriving {
                continue;
            }
            let found = self
                .conn()
                .prepare_cached(&has_file_sql(from))?
                .query_row([format!("{dir}/"), format!("{dir}0")], |_| Ok(()))
                .optional()?;
            if found.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether any live path lies in `from .. to` (a subdirectory's range).
    fn has_live_under(&self, source: Source, from: &str, to: &str) -> Result<bool> {
        self.conn()
            .prepare_cached(&has_live_sql(source))?
            .query_row(params![from, to], |_| Ok(()))
            .optional()
            .map(|r| r.is_some())
    }
}

/// `?2` is the range's end; at the folder's top there is none, and the
/// clause becomes a no-op so the parameters keep their numbers.
fn bound(bounded: bool) -> &'static str {
    if bounded { "path < ?2" } else { "?2 IS NULL" }
}

fn next_in_subdir_sql(from: Source, bounded: bool) -> String {
    format!(
        "SELECT path FROM {} WHERE path >= ?1 AND {} \
         AND instr(substr(path, ?3), '/') > 0 ORDER BY path LIMIT 1",
        from.table,
        bound(bounded)
    )
}

fn files_between_sql(from: Source, bounded: bool) -> String {
    format!(
        "SELECT path, size, mtime FROM {} WHERE path >= ?1 AND {} AND {} ORDER BY path",
        from.table,
        bound(bounded),
        from.live
    )
}

fn paths_under_sql(from: Source, bounded: bool) -> String {
    format!(
        "SELECT path FROM {} WHERE path >= ?1 AND {} ORDER BY path",
        from.table,
        bound(bounded)
    )
}

fn brief_sql(from: Source) -> String {
    format!(
        "SELECT path, size, mtime FROM {} WHERE path = ?1 AND {}",
        from.table, from.live
    )
}

fn brief_row(r: &rusqlite::Row<'_>) -> Result<FileBrief> {
    Ok(FileBrief {
        path: r.get(0)?,
        size: r.get::<_, i64>(1)? as u64,
        mtime: r.get(2)?,
    })
}

fn has_live_sql(from: Source) -> String {
    format!(
        "SELECT 1 FROM {} WHERE path >= ?1 AND path < ?2 AND {} LIMIT 1",
        from.table, from.live
    )
}

fn has_file_sql(from: Source) -> String {
    format!(
        "SELECT 1 FROM {} WHERE path >= ?1 AND path < ?2 AND {} AND {NOT_MARK} LIMIT 1",
        from.table, from.live
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(ix: &Index, sql: &str) -> Vec<String> {
        let mut stmt = ix
            .conn()
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        let args = vec!["x"; stmt.parameter_count()];
        stmt.query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap()
    }

    /// Every query of a page seeks the path index: a table scan would read
    /// all of a million-file folder for one page.
    #[test]
    fn listing_queries_search_the_path_index() {
        let ix = Index::open_memory("list_plan").unwrap();
        for from in [FILES, ARRIVING] {
            let mut queries = vec![has_live_sql(from), has_file_sql(from), brief_sql(from)];
            for bounded in [true, false] {
                queries.push(next_in_subdir_sql(from, bounded));
                queries.push(files_between_sql(from, bounded));
                queries.push(paths_under_sql(from, bounded));
            }
            let index = format!("sqlite_autoindex_{}", from.table);
            for q in &queries {
                let p = plan(&ix, q);
                assert!(
                    p.iter()
                        .any(|d| d.starts_with("SEARCH") && d.contains(&index)),
                    "{q}: {p:?}"
                );
                assert!(!p.iter().any(|d| d.starts_with("SCAN")), "{q}: {p:?}");
            }
        }
        // These two read the index alone, not the rows.
        for q in [
            next_in_subdir_sql(FILES, true),
            paths_under_sql(FILES, false),
        ] {
            let p = plan(&ix, &q);
            assert!(p.iter().any(|d| d.contains("COVERING INDEX")), "{q}: {p:?}");
        }
    }
}
