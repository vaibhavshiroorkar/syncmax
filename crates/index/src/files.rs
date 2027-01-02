//! Current entries, one per path, tombstones included.

use rusqlite::{OptionalExtension, Row, params};
use syncmax_types::{ChunkId, ChunkRef, DeviceId, Entry, Mtime};

use crate::codec::{ChunkTable, ENTRY_COLS, blob32, encode_vv, entry_at};
use crate::{Index, NOT_MARK, Result};

/// How a version's chunk list differs from a base list the receiver may
/// hold: the base is named by path and list hash. The added entries are
/// rows `start .. start + added` of the new list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delta {
    pub base_path: String,
    pub base_hash: [u8; 32],
    pub start: u32,
    pub removed: u32,
    pub added: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub id: i64,
    pub entry: Entry,
    /// Local sequence at which this version was recorded.
    pub seq: u64,
    /// Peer this version came from; None for a local scan.
    pub source: Option<DeviceId>,
    pub delta: Option<Delta>,
    /// A change made here and kept here, not sent (receive only, D27). Its
    /// version is the one it started from, not bumped: it becomes a new
    /// version only when it is released to the other devices.
    pub private: bool,
    pub presence: Presence,
}

impl FileRow {
    /// A live version whose bytes are at its path, as far as the index
    /// knows.
    pub fn here(&self) -> bool {
        !self.entry.deleted && self.presence == Presence::Here
    }
}

/// Whether a live file's bytes are on this device (D47).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Presence {
    #[default]
    Here,
    /// The user removed it from this device only: other devices keep it.
    Removed,
    /// Removed, and asked back: the next version that can be fetched is
    /// placed here again.
    Wanted,
}

/// The version a private row started from (D27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseRow {
    pub id: i64,
    pub entry: Entry,
    /// Peer that version came from; None if this device made it.
    pub source: Option<DeviceId>,
}

/// Where a chunk's bytes can be read on this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub path: String,
    pub offset: u64,
    pub len: u32,
}

pub(crate) const FILE_COLS: &str = "id, path, size, mtime, version, deleted, origin, list_hash, chunk_count, \
     seq, source, base_path, base_hash, sp_start, sp_removed, sp_added, private, absent";

pub(crate) fn delta_at(row: &Row, at: usize) -> Result<Option<Delta>> {
    let base_path: Option<String> = row.get(at)?;
    Ok(match base_path {
        Some(base_path) => Some(Delta {
            base_path,
            base_hash: blob32(row, at + 1)?,
            start: row.get(at + 2)?,
            removed: row.get(at + 3)?,
            added: row.get(at + 4)?,
        }),
        None => None,
    })
}

pub(crate) fn file_row(row: &Row) -> Result<FileRow> {
    let source: Option<Vec<u8>> = row.get(10)?;
    Ok(FileRow {
        id: row.get(0)?,
        entry: entry_at(row, 1)?,
        seq: row.get(9)?,
        source: source.and_then(|s| DeviceId::from_slice(&s)),
        delta: delta_at(row, 11)?,
        private: row.get(16)?,
        presence: match row.get(17)? {
            0 => Presence::Here,
            1 => Presence::Removed,
            2 => Presence::Wanted,
            _ => return Err(rusqlite::Error::InvalidQuery),
        },
    })
}

/// The executor asks this for every need it applies, so it must use the
/// `files_path_nocase` index: a table scan per call cost 2 s of a 2,000-file
/// first sync (2026-12-16).
const CASE_TWIN: &str = "SELECT path FROM files WHERE path = ?1 COLLATE NOCASE AND path <> ?1
    AND deleted = 0 LIMIT 1";

/// The marker `decide::conflict_name` puts in a copy's name. LIKE ignores
/// ASCII case; the engine's parser checks the exact form.
const CONFLICT_COPY: &str = "deleted = 0 AND path LIKE '% (conflict, %'";

impl Index {
    pub fn get_file(&self, path: &str) -> Result<Option<FileRow>> {
        let sql = format!("SELECT {FILE_COLS} FROM files WHERE path = ?1");
        self.conn()
            .prepare_cached(&sql)?
            .query_row([path], file_row)
            .optional()
    }

    /// Record a new version of a path with a fresh local sequence, replacing
    /// whatever was there. `chunks` must be empty for a tombstone. The row
    /// is shared: a private row there and its base are gone. A live version
    /// keeps the path's [`Presence`]: whoever puts the bytes there says so
    /// with [`Index::set_presence`]. Forgetting that is harmless (the next
    /// scan sees the file), while a path wrongly called here is not: the
    /// scan would take its missing file for a delete (D47).
    pub fn put_file(
        &self,
        e: &Entry,
        source: Option<DeviceId>,
        delta: Option<&Delta>,
        chunks: &[ChunkRef],
    ) -> Result<FileRow> {
        self.delete_base(&e.path)?;
        self.write_file(e, source, delta, chunks, false)
    }

    /// Record a change kept on this device (D27). `base` is the version it
    /// started from, with its chunks and source; None keeps the base
    /// already recorded for the path (a private row changed again), or
    /// none (a file made here).
    pub fn put_private(
        &self,
        e: &Entry,
        delta: Option<&Delta>,
        chunks: &[ChunkRef],
        base: Option<(&Entry, Option<DeviceId>, &[ChunkRef])>,
    ) -> Result<FileRow> {
        if let Some((b, source, list)) = base {
            self.put_base(b, source, list)?;
        }
        self.write_file(e, None, delta, chunks, true)
    }

    fn write_file(
        &self,
        e: &Entry,
        source: Option<DeviceId>,
        delta: Option<&Delta>,
        chunks: &[ChunkRef],
        private: bool,
    ) -> Result<FileRow> {
        self.log_change(self.get_file(&e.path)?.as_ref(), e)?;
        let seq = self.next_seq()?;
        let sql = format!(
            "INSERT INTO files ({ENTRY_COLS}, seq, source, base_path, base_hash, sp_start, \
             sp_removed, sp_added, private) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, \
             ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(path) DO UPDATE SET size = excluded.size, mtime = excluded.mtime,
               version = excluded.version, deleted = excluded.deleted, origin = excluded.origin,
               list_hash = excluded.list_hash, chunk_count = excluded.chunk_count,
               seq = excluded.seq, source = excluded.source, base_path = excluded.base_path,
               base_hash = excluded.base_hash, sp_start = excluded.sp_start,
               sp_removed = excluded.sp_removed, sp_added = excluded.sp_added,
               private = excluded.private,
               absent = CASE WHEN excluded.deleted THEN 0 ELSE absent END"
        );
        self.conn().prepare_cached(&sql)?.execute(params![
            e.path,
            e.size,
            e.mtime,
            encode_vv(&e.version),
            e.deleted,
            e.origin.as_bytes().as_slice(),
            e.list_hash.as_slice(),
            e.chunk_count,
            seq,
            source.map(|s| s.as_bytes().to_vec()),
            delta.map(|d| d.base_path.clone()),
            delta.map(|d| d.base_hash.to_vec()),
            delta.map(|d| d.start),
            delta.map(|d| d.removed),
            delta.map(|d| d.added),
            private,
        ])?;
        let row = self.get_file(&e.path)?.expect("row just written");
        self.put_chunks(ChunkTable::File, row.id, chunks)?;
        Ok(row)
    }

    pub fn set_presence(&self, path: &str, p: Presence) -> Result<()> {
        self.conn()
            .prepare_cached("UPDATE files SET absent = ?2 WHERE path = ?1")?
            .execute(params![path, p as i64])?;
        Ok(())
    }

    /// Whether `path`, or a file under it if it is a directory, was removed
    /// from this device only.
    pub fn any_absent(&self, path: &str) -> Result<bool> {
        self.conn()
            .prepare_cached(
                "SELECT 1 FROM files WHERE absent != 0
                   AND (path = ?1 OR (path > ?1 || '/' AND path < ?1 || '0')) LIMIT 1",
            )?
            .query_row([path], |_| Ok(()))
            .optional()
            .map(|r| r.is_some())
    }

    /// The live rows at `path`, and under it if it is a directory.
    pub fn live_at_or_under(&self, path: &str) -> Result<Vec<FileRow>> {
        let sql = format!(
            "SELECT {FILE_COLS} FROM files WHERE deleted = 0
               AND (path = ?1 OR (path > ?1 || '/' AND path < ?1 || '0')) ORDER BY path"
        );
        self.conn()
            .prepare_cached(&sql)?
            .query_map([path], file_row)?
            .collect()
    }

    /// Forget a path: its row, chunks and base. Only for a private row
    /// no other device has seen (D27); a shared path keeps a tombstone.
    pub fn remove_file(&self, path: &str) -> Result<()> {
        if let Some(row) = self.get_file(path)? {
            self.delete_chunks(ChunkTable::File, row.id)?;
            self.conn()
                .prepare_cached("DELETE FROM files WHERE id = ?1")?
                .execute([row.id])?;
        }
        self.delete_base(path)
    }

    /// Private rows in path order.
    pub fn private_rows(&self) -> Result<Vec<FileRow>> {
        let sql = format!("SELECT {FILE_COLS} FROM files WHERE private = 1 ORDER BY path");
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let rows = stmt.query_map([], file_row)?;
        rows.collect()
    }

    pub fn private_count(&self) -> Result<u64> {
        self.conn()
            .query_row("SELECT COUNT(*) FROM files WHERE private = 1", [], |r| {
                r.get(0)
            })
    }

    /// The version the private row at `path` started from, if any.
    pub fn get_base(&self, path: &str) -> Result<Option<BaseRow>> {
        let sql = format!("SELECT id, {ENTRY_COLS}, source FROM private_base WHERE path = ?1");
        self.conn()
            .prepare_cached(&sql)?
            .query_row([path], |r| {
                let source: Option<Vec<u8>> = r.get(9)?;
                Ok(BaseRow {
                    id: r.get(0)?,
                    entry: entry_at(r, 1)?,
                    source: source.and_then(|s| DeviceId::from_slice(&s)),
                })
            })
            .optional()
    }

    pub fn base_chunks(&self, base_id: i64) -> Result<Vec<ChunkRef>> {
        self.get_chunks(ChunkTable::Base, base_id)
    }

    fn put_base(&self, e: &Entry, source: Option<DeviceId>, chunks: &[ChunkRef]) -> Result<()> {
        self.delete_base(&e.path)?;
        let sql = format!(
            "INSERT INTO private_base ({ENTRY_COLS}, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
        );
        self.conn().prepare_cached(&sql)?.execute(params![
            e.path,
            e.size,
            e.mtime,
            encode_vv(&e.version),
            e.deleted,
            e.origin.as_bytes().as_slice(),
            e.list_hash.as_slice(),
            e.chunk_count,
            source.map(|s| s.as_bytes().to_vec()),
        ])?;
        let id = self.conn().last_insert_rowid();
        self.put_chunks(ChunkTable::Base, id, chunks)
    }

    fn delete_base(&self, path: &str) -> Result<()> {
        let id: Option<i64> = self
            .conn()
            .prepare_cached("SELECT id FROM private_base WHERE path = ?1")?
            .query_row([path], |r| r.get(0))
            .optional()?;
        if let Some(id) = id {
            self.delete_chunks(ChunkTable::Base, id)?;
            self.conn()
                .prepare_cached("DELETE FROM private_base WHERE id = ?1")?
                .execute([id])?;
        }
        Ok(())
    }

    /// Update the stored mtime only: the scanner saw a new mtime but the
    /// same bytes. No new version, no new sequence.
    pub fn set_file_mtime(&self, path: &str, mtime: Mtime) -> Result<()> {
        self.conn()
            .prepare_cached("UPDATE files SET mtime = ?2 WHERE path = ?1")?
            .execute(params![path, mtime])?;
        Ok(())
    }

    pub fn file_chunks(&self, file_id: i64) -> Result<Vec<ChunkRef>> {
        self.get_chunks(ChunkTable::File, file_id)
    }

    /// Up to `limit` entries recorded after `seq`, oldest first.
    pub fn files_since(&self, seq: u64, limit: usize) -> Result<Vec<FileRow>> {
        let sql = format!("SELECT {FILE_COLS} FROM files WHERE seq > ?1 ORDER BY seq LIMIT ?2");
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let rows = stmt.query_map(params![seq, limit as i64], file_row)?;
        rows.collect()
    }

    /// Every entry in path order.
    pub fn for_each_file(&self, mut f: impl FnMut(FileRow)) -> Result<()> {
        let sql = format!("SELECT {FILE_COLS} FROM files ORDER BY path");
        let mut stmt = self.conn().prepare(&sql)?;
        for row in stmt.query_map([], file_row)? {
            f(row?);
        }
        Ok(())
    }

    /// A live path that differs from `path` only in ASCII case, if any.
    pub fn case_twin(&self, path: &str) -> Result<Option<String>> {
        self.conn()
            .prepare_cached(CASE_TWIN)?
            .query_row([path], |r| r.get(0))
            .optional()
    }

    /// Live entries whose path holds the conflict-copy marker, in path
    /// order. The engine parses the names; the marker can also sit in a
    /// directory name, which the parser rejects.
    pub fn conflict_copies(&self) -> Result<Vec<FileRow>> {
        let sql = format!("SELECT {FILE_COLS} FROM files WHERE {CONFLICT_COPY} ORDER BY path");
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let rows = stmt.query_map([], file_row)?;
        rows.collect()
    }

    /// Files on this device.
    pub fn live_file_count(&self) -> Result<u64> {
        self.conn().query_row(
            &format!("SELECT COUNT(*) FROM files WHERE deleted = 0 AND absent = 0 AND {NOT_MARK}"),
            [],
            |r| r.get(0),
        )
    }

    /// A chunk list with this hash held anywhere locally (a live file or a
    /// history version), so a splice against it can be applied.
    pub fn list_by_hash(&self, hash: &[u8; 32]) -> Result<Option<Vec<ChunkRef>>> {
        let file: Option<i64> = self
            .conn()
            .prepare_cached(
                "SELECT id FROM files WHERE list_hash = ?1 AND deleted = 0 AND private = 0 LIMIT 1",
            )?
            .query_row([hash.as_slice()], |r| r.get(0))
            .optional()?;
        if let Some(id) = file {
            return self.get_chunks(ChunkTable::File, id).map(Some);
        }
        let hist: Option<i64> = self
            .conn()
            .prepare_cached("SELECT id FROM history WHERE list_hash = ?1 LIMIT 1")?
            .query_row([hash.as_slice()], |r| r.get(0))
            .optional()?;
        match hist {
            Some(id) => self.get_chunks(ChunkTable::History, id).map(Some),
            None => Ok(None),
        }
    }

    /// Places on this device that should hold a chunk, live files first.
    /// Callers must verify the bytes: a file may have changed since its scan.
    pub fn chunk_locations(&self, id: &ChunkId, limit: usize) -> Result<Vec<Location>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT f.path, c.off, c.len FROM file_chunks c JOIN files f ON f.id = c.owner
               WHERE c.id = ?1 AND f.private = 0 AND f.absent = 0
             UNION ALL
             SELECT h.stored, c.off, c.len FROM history_chunks c JOIN history h ON h.id = c.owner
               WHERE c.id = ?1
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![id.as_bytes().as_slice(), limit as i64], |r| {
            Ok(Location {
                path: r.get(0)?,
                offset: r.get(1)?,
                len: r.get(2)?,
            })
        })?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_twin_uses_an_index_not_a_table_scan() {
        let ix = Index::open_memory("case_twin_plan").unwrap();
        let sql = format!("EXPLAIN QUERY PLAN {CASE_TWIN}");
        let mut stmt = ix.conn().prepare(&sql).unwrap();
        let plan: Vec<String> = stmt
            .query_map(["x"], |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        assert!(
            plan.iter().any(|d| d.contains("files_path_nocase")),
            "{plan:?}"
        );
    }
}
