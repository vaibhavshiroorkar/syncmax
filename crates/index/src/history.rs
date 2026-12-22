//! Replaced and deleted versions, kept as whole files under `.syncmax/history`.

use rusqlite::{Row, params};
use syncmax_types::{ChunkRef, Entry, Mtime};

use crate::codec::{ChunkTable, blob32, encode_vv};
use crate::{Index, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub id: i64,
    /// The version as it was, with its original path.
    pub entry: Entry,
    /// Where the bytes are now (folder-relative).
    pub stored: String,
    pub stored_at: Mtime,
    /// "replaced", "deleted" or "conflict".
    pub reason: String,
}

const COLS: &str =
    "id, path, size, mtime, version, 0, origin, list_hash, chunk_count, stored, stored_at, reason";

/// Days a replaced or deleted version stays unless the user picks another
/// number (rule 2).
pub const DEFAULT_KEEP_DAYS: u32 = 30;

/// How much history this device keeps for a folder (D31). Each device
/// picks its own: the settings do not sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistorySettings {
    /// Days a version stays; None keeps it until the size limit or the
    /// user removes it.
    pub keep_days: Option<u32>,
    /// Most bytes of kept versions; None has no limit.
    pub max_bytes: Option<u64>,
}

impl Default for HistorySettings {
    fn default() -> Self {
        Self {
            keep_days: Some(DEFAULT_KEEP_DAYS),
            max_bytes: None,
        }
    }
}

fn history_row(r: &Row) -> Result<HistoryRow> {
    let version: Vec<u8> = r.get(4)?;
    Ok(HistoryRow {
        id: r.get(0)?,
        entry: Entry {
            path: r.get(1)?,
            size: r.get(2)?,
            mtime: r.get(3)?,
            version: crate::codec::decode_vv(&version),
            deleted: false,
            origin: syncmax_types::DeviceId(blob32(r, 6)?),
            list_hash: blob32(r, 7)?,
            chunk_count: r.get(8)?,
        },
        stored: r.get(9)?,
        stored_at: r.get(10)?,
        reason: r.get(11)?,
    })
}

impl Index {
    pub fn add_history(
        &self,
        e: &Entry,
        stored: &str,
        chunks: &[ChunkRef],
        stored_at: Mtime,
        reason: &str,
    ) -> Result<i64> {
        self.conn()
            .prepare_cached(
                "INSERT INTO history (path, stored, size, mtime, version, origin, list_hash,
                   chunk_count, stored_at, reason)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?
            .execute(params![
                e.path,
                stored,
                e.size,
                e.mtime,
                encode_vv(&e.version),
                e.origin.as_bytes().as_slice(),
                e.list_hash.as_slice(),
                e.chunk_count,
                stored_at,
                reason
            ])?;
        let id = self.conn().last_insert_rowid();
        self.put_chunks(ChunkTable::History, id, chunks)?;
        Ok(id)
    }

    /// History versions, newest first. `path` filters to one original path.
    pub fn history(&self, path: Option<&str>) -> Result<Vec<HistoryRow>> {
        let sql = format!(
            "SELECT {COLS} FROM history WHERE ?1 IS NULL OR path = ?1 ORDER BY stored_at DESC, id DESC"
        );
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let rows = stmt.query_map([path], history_row)?;
        rows.collect()
    }

    pub fn history_by_id(&self, id: i64) -> Result<Option<HistoryRow>> {
        use rusqlite::OptionalExtension;
        let sql = format!("SELECT {COLS} FROM history WHERE id = ?1");
        self.conn()
            .prepare_cached(&sql)?
            .query_row([id], history_row)
            .optional()
    }

    /// The chunk list of a kept version.
    pub fn history_chunks(&self, id: i64) -> Result<Vec<ChunkRef>> {
        self.get_chunks(ChunkTable::History, id)
    }

    /// Versions stored before `cutoff`, oldest first: candidates for pruning.
    pub fn history_before(&self, cutoff: Mtime) -> Result<Vec<HistoryRow>> {
        let sql = format!("SELECT {COLS} FROM history WHERE stored_at < ?1 ORDER BY stored_at");
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let rows = stmt.query_map([cutoff], history_row)?;
        rows.collect()
    }

    pub fn history_bytes(&self) -> Result<u64> {
        Ok(self.history_count_bytes()?.1)
    }

    /// How many versions are kept, and their bytes.
    pub fn history_count_bytes(&self) -> Result<(u64, u64)> {
        self.conn().query_row(
            "SELECT COUNT(*), COALESCE(SUM(size), 0) FROM history",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    pub fn remove_history(&self, id: i64) -> Result<()> {
        self.delete_chunks(ChunkTable::History, id)?;
        self.conn()
            .prepare_cached("DELETE FROM history WHERE id = ?1")?
            .execute([id])?;
        Ok(())
    }
}
