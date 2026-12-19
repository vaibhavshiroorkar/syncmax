//! One directory's children, read from the `files` table for the app's
//! files list (D24). Paths are flat strings, so a directory is the set of
//! paths that start with `dir/`. A folder may hold a million files (plan
//! target), so a page never reads a subdirectory's contents: on meeting a
//! path inside one, the scan jumps past it. `dir/sub/...` sorts before
//! `dir/sub0` because `/` (0x2F) comes right before `0` (0x30).
//!
//! Order is SQLite's BINARY order of the paths (UTF-8 bytes), which keeps
//! every step an index seek: `B.txt` lists before `a.txt`.

use rusqlite::{OptionalExtension, params};

use crate::files::{FILE_COLS, FileRow, file_row};
use crate::{Index, Result};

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
    /// that hold at least one live file, after the subdirectory `after`.
    /// One index seek per subdirectory; files directly in `dir` are passed
    /// over inside the index without reading their rows.
    pub fn list_dirs(&self, dir: &str, after: Option<&str>, limit: usize) -> Result<Vec<String>> {
        let r = Range::of(dir);
        let mut lo = after.map_or_else(|| r.prefix.clone(), |a| r.past(a));
        let mut out = Vec::new();
        while out.len() < limit {
            let Some(path) = self.next_in_subdir(&r, &lo)? else {
                break;
            };
            let name = r.child(&path).0.to_string();
            lo = r.past(&name);
            if self.has_live_under(&format!("{}{name}/", r.prefix), &lo)? {
                out.push(name);
            }
        }
        Ok(out)
    }

    /// Up to `limit` live files directly in `dir` ("" for the folder's
    /// top), after the file named `after`. The files between two
    /// subdirectories are one range read; a subdirectory's contents are
    /// never read.
    pub fn list_files(&self, dir: &str, after: Option<&str>, limit: usize) -> Result<Vec<FileRow>> {
        let r = Range::of(dir);
        // `gt`: the last file returned; `lo`: where the next subdirectory
        // search starts.
        let mut gt = after.map_or_else(String::new, |a| format!("{}{a}", r.prefix));
        let mut lo = if gt.is_empty() {
            r.prefix.clone()
        } else {
            gt.clone()
        };
        let mut out = Vec::new();
        while out.len() < limit {
            // Every path before the next subdirectory's first one is a
            // file directly in `dir`.
            let sub = self.next_in_subdir(&r, &lo)?;
            let upper = sub.as_deref().or(r.end.as_deref());
            let rows = self.files_between(&gt, &lo, upper, limit - out.len())?;
            let full = rows.len() == limit - out.len();
            for row in rows {
                gt.clone_from(&row.entry.path);
                if !row.entry.deleted {
                    out.push(row);
                }
            }
            if full {
                // Tombstones may have taken places: go on from the last row.
                lo.clone_from(&gt);
                continue;
            }
            match sub {
                Some(p) => lo = r.past(r.child(&p).0),
                None => break,
            }
        }
        Ok(out)
    }

    /// The first path at or after `lo` that lies in a subdirectory of the
    /// range. Reads only the path index (it covers the query).
    fn next_in_subdir(&self, r: &Range, lo: &str) -> Result<Option<String>> {
        // substr counts characters, so the offset is the prefix's length
        // in characters, not bytes.
        let from = r.prefix.chars().count() as i64 + 1;
        self.conn()
            .prepare_cached(&next_in_subdir_sql(r.end.is_some()))?
            .query_row(params![lo, r.end, from], |row| row.get(0))
            .optional()
    }

    /// Up to `limit` rows past both `gt` (exclusive) and `lo` (inclusive)
    /// and before `upper` (no upper bound if None), tombstones included, in
    /// path order. The larger lower bound goes to SQLite alone, so the
    /// seek lands past a skipped subdirectory instead of filtering it.
    fn files_between(
        &self,
        gt: &str,
        lo: &str,
        upper: Option<&str>,
        limit: usize,
    ) -> Result<Vec<FileRow>> {
        // Rust and SQLite's BINARY order both compare the UTF-8 bytes.
        let (from, inclusive) = if gt >= lo { (gt, false) } else { (lo, true) };
        self.conn()
            .prepare_cached(&files_between_sql(FILE_COLS, inclusive, upper.is_some()))?
            .query_map(params![from, upper, limit as i64], file_row)?
            .collect()
    }

    /// Whether any live path lies in `from .. to` (a subdirectory's range).
    fn has_live_under(&self, from: &str, to: &str) -> Result<bool> {
        self.conn()
            .prepare_cached(HAS_LIVE)?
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

fn next_in_subdir_sql(bounded: bool) -> String {
    format!(
        "SELECT path FROM files WHERE path >= ?1 AND {} \
         AND instr(substr(path, ?3), '/') > 0 ORDER BY path LIMIT 1",
        bound(bounded)
    )
}

fn files_between_sql(cols: &str, inclusive: bool, bounded: bool) -> String {
    let op = if inclusive { ">=" } else { ">" };
    format!(
        "SELECT {cols} FROM files WHERE path {op} ?1 AND {} ORDER BY path LIMIT ?3",
        bound(bounded)
    )
}

const HAS_LIVE: &str = "SELECT 1 FROM files WHERE path >= ?1 AND path < ?2 AND deleted = 0 LIMIT 1";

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
        let mut queries = vec![HAS_LIVE.to_string()];
        for bounded in [true, false] {
            queries.push(next_in_subdir_sql(bounded));
            for inclusive in [true, false] {
                queries.push(files_between_sql(FILE_COLS, inclusive, bounded));
            }
        }
        for q in &queries {
            let p = plan(&ix, q);
            assert!(
                p.iter()
                    .any(|d| d.starts_with("SEARCH") && d.contains("sqlite_autoindex_files")),
                "{q}: {p:?}"
            );
        }
        // The subdirectory search reads the index alone, not the rows.
        let p = plan(&ix, &next_in_subdir_sql(true));
        assert!(p.iter().any(|d| d.contains("COVERING INDEX")), "{p:?}");
    }
}
