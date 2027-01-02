//! What happened to a folder's files, as this device recorded it (D60).
//!
//! [`Index::log_change`] runs inside the write that records a file, so the
//! log and the index cannot disagree, and every way a change arrives (a
//! scan, a peer, the app) is covered. Each device writes its own log: none
//! of it travels, so devices on older versions do not matter.
//!
//! A rename reaches the index as a new file and a delete. Two such rows
//! with the same content, by the same device, within [`PAIR_MS`], become
//! one "moved" row.

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Row, params};
use syncmax_types::{DeviceId, Entry};

use crate::codec::blob32;
use crate::{FileRow, Index, Result};

/// How far apart the two halves of a rename may be recorded.
const PAIR_MS: i64 = 2 * 60 * 1000;

/// Days and rows a folder's log keeps, whichever is less.
const KEEP_MS: i64 = 90 * 24 * 60 * 60 * 1000;
const KEEP_ROWS: i64 = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityRow {
    pub id: i64,
    /// When this device recorded it, milliseconds since 1970.
    pub at_ms: i64,
    /// "added", "changed", "moved", "deleted" or "restored".
    pub action: String,
    pub path: String,
    /// Where a moved file was before.
    pub from_path: Option<String>,
    /// The device that did it.
    pub origin: DeviceId,
}

/// Which rows [`Index::activity`] answers.
#[derive(Debug, Clone, Default)]
pub struct ActivityQuery {
    /// Only about this file, now or before a move.
    pub path: Option<String>,
    /// Only paths with this in them, in any letter case (ASCII).
    pub find: Option<String>,
    pub limit: u32,
}

fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_millis() as i64)
}

fn activity_row(r: &Row) -> Result<ActivityRow> {
    Ok(ActivityRow {
        id: r.get(0)?,
        at_ms: r.get(1)?,
        action: r.get(2)?,
        path: r.get(3)?,
        from_path: r.get(4)?,
        origin: DeviceId(blob32(r, 5)?),
    })
}

impl Index {
    /// Log what recording `e` over `prior` means, if it means anything to
    /// the user: a new time or sequence does not.
    pub(crate) fn log_change(&self, prior: Option<&FileRow>, e: &Entry) -> Result<()> {
        let live = prior.map(|p| &p.entry).filter(|p| !p.deleted);
        let (action, content) = match live {
            None if e.deleted => return Ok(()),
            None => ("added", e),
            Some(old) if e.deleted => ("deleted", old),
            Some(old) if old.same_content(e) => return Ok(()),
            Some(_) => ("changed", e),
        };
        // Empty files all have the same content: no telling which moved.
        if content.size > 0 && action != "changed" && self.join_move(action, content, e)? {
            return Ok(());
        }
        self.conn()
            .prepare_cached(
                "INSERT INTO activity (at, action, path, origin, hash) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?
            .execute(params![
                now_ms(),
                action,
                e.path,
                e.origin.as_bytes().as_slice(),
                content.list_hash.as_slice()
            ])?;
        Ok(())
    }

    /// Turn the other half of a move, if it is logged, into the whole move.
    fn join_move(&self, action: &str, content: &Entry, e: &Entry) -> Result<bool> {
        let other = if action == "added" {
            "deleted"
        } else {
            "added"
        };
        let rows: Vec<(i64, String)> = self
            .conn()
            .prepare_cached(
                "SELECT id, path FROM activity
                 WHERE hash = ?1 AND action = ?2 AND origin = ?3 AND at >= ?4
                 ORDER BY id DESC LIMIT 5",
            )?
            .query_map(
                params![
                    content.list_hash.as_slice(),
                    other,
                    e.origin.as_bytes().as_slice(),
                    now_ms() - PAIR_MS
                ],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
            .collect::<Result<_>>()?;
        let mut found = None;
        for (id, path) in rows {
            let live = self.get_file(&path)?.is_some_and(|r| !r.entry.deleted);
            if action == "added" {
                // Only the last one deleted: if that was this path, the
                // file is back, and nothing moved.
                found = (path != e.path && !live).then_some((id, path));
                break;
            }
            // A file that is gone again is not where this one went.
            if path != e.path && live {
                found = Some((id, path));
                break;
            }
        }
        let Some((id, path)) = found else {
            return Ok(false);
        };
        let (from, to) = if action == "added" {
            (&path, &e.path)
        } else {
            (&e.path, &path)
        };
        self.conn()
            .prepare_cached(
                "UPDATE activity SET action = 'moved', from_path = ?2, path = ?3 WHERE id = ?1",
            )?
            .execute(params![id, from, to])?;
        Ok(true)
    }

    /// The newest row's id; 0 in an empty log.
    pub fn last_activity(&self) -> Result<i64> {
        self.conn()
            .query_row("SELECT COALESCE(MAX(id), 0) FROM activity", [], |r| {
                r.get(0)
            })
    }

    /// What was logged for `path` after row `after` was a restore.
    pub fn log_restored(&self, path: &str, after: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE activity SET action = 'restored' WHERE path = ?1 AND id > ?2",
            params![path, after],
        )?;
        Ok(())
    }

    /// The log, newest first.
    pub fn activity(&self, q: &ActivityQuery) -> Result<Vec<ActivityRow>> {
        let find = q.find.as_ref().map(|f| f.to_ascii_lowercase());
        let mut stmt = self.conn().prepare_cached(
            "SELECT id, at, action, path, from_path, origin FROM activity
             WHERE (?1 IS NULL OR path = ?1 OR from_path = ?1)
               AND (?2 IS NULL OR instr(lower(path), ?2) OR instr(lower(from_path), ?2))
             ORDER BY id DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![q.path, find, q.limit], activity_row)?;
        rows.collect()
    }

    /// Forget what is too old, and the oldest rows over the limit.
    pub fn prune_activity(&self) -> Result<()> {
        self.conn().execute(
            "DELETE FROM activity WHERE at < ?1 OR id <= (
               SELECT id FROM activity ORDER BY id DESC LIMIT 1 OFFSET ?2)",
            params![now_ms() - KEEP_MS, KEEP_ROWS],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use syncmax_types::VersionVector;

    use super::*;

    const ME: DeviceId = DeviceId([1; 32]);
    const PHONE: DeviceId = DeviceId([2; 32]);

    fn put(ix: &Index, path: &str, content: u8, by: DeviceId) {
        let e = Entry {
            path: path.into(),
            size: if content == 0 { 0 } else { 10 },
            mtime: 5,
            version: VersionVector::default().bumped(by),
            deleted: false,
            origin: by,
            list_hash: [content; 32],
            chunk_count: 0,
        };
        ix.put_file(&e, None, None, &[]).unwrap();
    }

    fn delete(ix: &Index, path: &str, by: DeviceId) {
        let old = ix.get_file(path).unwrap().unwrap().entry;
        let e = Entry {
            size: 0,
            deleted: true,
            origin: by,
            list_hash: [0; 32],
            ..old
        };
        ix.put_file(&e, None, None, &[]).unwrap();
    }

    fn log(ix: &Index) -> Vec<String> {
        let q = ActivityQuery {
            limit: 100,
            ..Default::default()
        };
        let rows = ix.activity(&q).unwrap();
        rows.iter()
            .rev()
            .map(|r| {
                let from = r.from_path.as_deref().map(|f| format!("{f} to "));
                let who = if r.origin == ME { "me" } else { "phone" };
                format!("{who} {} {}{}", r.action, from.unwrap_or_default(), r.path)
            })
            .collect()
    }

    fn index(name: &str) -> Index {
        Index::open_memory(name).unwrap()
    }

    #[test]
    fn what_matters_is_logged_once() {
        let ix = index("log-once");
        put(&ix, "a", 1, ME);
        // The same again: a new time or sequence is no news.
        put(&ix, "a", 1, ME);
        put(&ix, "a", 2, PHONE);
        delete(&ix, "a", PHONE);
        delete(&ix, "a", PHONE);
        assert_eq!(
            log(&ix),
            ["me added a", "phone changed a", "phone deleted a"]
        );
    }

    #[test]
    fn a_rename_is_one_row_whichever_half_comes_first() {
        let ix = index("log-move");
        put(&ix, "a", 1, ME);
        put(&ix, "b", 1, PHONE);
        delete(&ix, "a", PHONE);
        assert_eq!(log(&ix), ["me added a", "phone moved a to b"]);
        delete(&ix, "b", ME);
        put(&ix, "c", 1, ME);
        assert_eq!(log(&ix)[2..], ["me moved b to c"]);
    }

    #[test]
    fn what_is_not_a_rename_stays_two_rows() {
        let ix = index("log-not-move");
        // Two devices, two contents, or empty files.
        for (path, content) in [("a", 1), ("b", 2), ("c", 0)] {
            put(&ix, path, content, ME);
        }
        ix.conn().execute("UPDATE activity SET at = 0", []).unwrap();
        delete(&ix, "a", ME);
        put(&ix, "a2", 1, PHONE);
        delete(&ix, "b", ME);
        put(&ix, "b2", 3, ME);
        delete(&ix, "c", ME);
        put(&ix, "c2", 0, ME);
        // Deleted, and the same put back at the same place.
        delete(&ix, "a2", ME);
        put(&ix, "a2", 1, ME);
        assert!(
            !log(&ix).iter().any(|l| l.contains("moved")),
            "{:?}",
            log(&ix)
        );
    }

    #[test]
    fn old_rows_go_and_a_search_finds() {
        let ix = index("log-prune");
        put(&ix, "Trips/Goa.jpg", 1, ME);
        ix.conn().execute("UPDATE activity SET at = 0", []).unwrap();
        put(&ix, "notes.txt", 2, ME);
        let find = |path: Option<&str>, find: Option<&str>| {
            let q = ActivityQuery {
                path: path.map(Into::into),
                find: find.map(Into::into),
                limit: 9,
            };
            ix.activity(&q).unwrap().len()
        };
        assert_eq!(find(None, Some("goA")), 1);
        assert_eq!(find(Some("notes.txt"), None), 1);
        assert_eq!(find(Some("Goa.jpg"), None), 0);
        ix.prune_activity().unwrap();
        assert_eq!(log(&ix), ["me added notes.txt"]);
    }
}
