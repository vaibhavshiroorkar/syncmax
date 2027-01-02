//! Remote versions waiting to be applied. The engine decides what to do with
//! each one when it applies it, against the local entry at that moment.

use rusqlite::{OptionalExtension, Row, params};
use syncmax_types::{ChunkRef, DeviceId, Entry};

use crate::codec::{ChunkTable, ENTRY_COLS, blob32, encode_vv, entry_at};
use crate::files::{Delta, delta_at};
use crate::{Index, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedRow {
    pub id: i64,
    /// Peer that announced it, and so holds its chunks.
    pub peer: DeviceId,
    pub entry: Entry,
    /// False while the chunk list has not arrived yet.
    pub has_list: bool,
    /// The delta it came with, kept so it can travel on to other peers.
    pub delta: Option<Delta>,
}

const COLS: &str = "id, peer, path, size, mtime, version, deleted, origin, list_hash, chunk_count, \
     has_list, base_path, base_hash, sp_start, sp_removed, sp_added";

/// A need `n` that could replace or delete the local file `f`. A folder
/// (D57) holds nothing to lose.
const TOUCHING: &str = "f.deleted = 0 AND f.absent = 0 AND n.held = 0 \
     AND (?1 OR n.deleted = 0) AND substr(n.path, -16) != '/.syncmax-folder'";

fn need_row(r: &Row) -> Result<NeedRow> {
    Ok(NeedRow {
        id: r.get(0)?,
        peer: DeviceId(blob32(r, 1)?),
        entry: entry_at(r, 2)?,
        has_list: r.get(10)?,
        delta: delta_at(r, 11)?,
    })
}

impl Index {
    /// Store a need, replacing any older one for the same path. `chunks` is
    /// None when the list must still be fetched.
    pub fn put_need(
        &self,
        peer: &DeviceId,
        e: &Entry,
        delta: Option<&Delta>,
        chunks: Option<&[ChunkRef]>,
    ) -> Result<i64> {
        self.remove_need(&e.path)?;
        let sql = format!(
            "INSERT INTO needs (peer, {ENTRY_COLS}, has_list, base_path, base_hash, sp_start,
               sp_removed, sp_added)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)"
        );
        self.conn().prepare_cached(&sql)?.execute(params![
            peer.as_bytes().as_slice(),
            e.path,
            e.size,
            e.mtime,
            encode_vv(&e.version),
            e.deleted,
            e.origin.as_bytes().as_slice(),
            e.list_hash.as_slice(),
            e.chunk_count,
            chunks.is_some(),
            delta.map(|d| d.base_path.clone()),
            delta.map(|d| d.base_hash.to_vec()),
            delta.map(|d| d.start),
            delta.map(|d| d.removed),
            delta.map(|d| d.added),
        ])?;
        let id = self.conn().last_insert_rowid();
        if let Some(chunks) = chunks {
            self.put_chunks(ChunkTable::Need, id, chunks)?;
        }
        Ok(id)
    }

    /// The list for a need arrived (fetched in full from the peer).
    pub fn set_need_list(&self, id: i64, chunks: &[ChunkRef]) -> Result<()> {
        self.put_chunks(ChunkTable::Need, id, chunks)?;
        self.conn()
            .prepare_cached("UPDATE needs SET has_list = 1 WHERE id = ?1")?
            .execute([id])?;
        Ok(())
    }

    pub fn get_need(&self, path: &str) -> Result<Option<NeedRow>> {
        let sql = format!("SELECT {COLS} FROM needs WHERE path = ?1");
        self.conn()
            .prepare_cached(&sql)?
            .query_row([path], need_row)
            .optional()
    }

    /// Up to `limit` needs in arrival order, held ones included.
    pub fn needs(&self, limit: usize) -> Result<Vec<NeedRow>> {
        let sql = format!("SELECT {COLS} FROM needs ORDER BY id LIMIT ?1");
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let rows = stmt.query_map([limit as i64], need_row)?;
        rows.collect()
    }

    /// Up to `limit` needs not held back, in arrival order.
    pub fn needs_to_apply(&self, limit: usize) -> Result<Vec<NeedRow>> {
        let sql = format!("SELECT {COLS} FROM needs WHERE held = 0 ORDER BY id LIMIT ?1");
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let rows = stmt.query_map([limit as i64], need_row)?;
        rows.collect()
    }

    /// Needs not held for an ignored path: those the direction decides.
    pub fn need_count(&self) -> Result<u64> {
        self.conn()
            .query_row("SELECT COUNT(*) FROM needs WHERE held != 2", [], |r| {
                r.get(0)
            })
    }

    /// Needs the sync direction holds back (D27): not applied until the
    /// path or the direction changes, or a newer version arrives.
    pub fn held_count(&self) -> Result<u64> {
        self.conn()
            .query_row("SELECT COUNT(*) FROM needs WHERE held = 1", [], |r| {
                r.get(0)
            })
    }

    pub fn hold_need(&self, id: i64) -> Result<()> {
        self.conn()
            .prepare_cached("UPDATE needs SET held = 1 WHERE id = ?1")?
            .execute([id])?;
        Ok(())
    }

    /// Hold back a need because its path is ignored here (D28). Kept apart
    /// from the direction's holds (`held = 2`): a direction change does not
    /// release it, and it does not count as skipped by the direction.
    pub fn hold_ignored_need(&self, id: i64) -> Result<()> {
        self.conn()
            .prepare_cached("UPDATE needs SET held = 2 WHERE id = ?1")?
            .execute([id])?;
        Ok(())
    }

    /// Release every need held for an ignored path, to decide again.
    pub fn clear_ignored_holds(&self) -> Result<()> {
        self.conn()
            .execute("UPDATE needs SET held = 0 WHERE held = 2", [])?;
        Ok(())
    }

    /// Changes from other devices to paths ignored here.
    pub fn ignored_need_count(&self) -> Result<u64> {
        self.conn()
            .query_row("SELECT COUNT(*) FROM needs WHERE held = 2", [], |r| {
                r.get(0)
            })
    }

    /// Decide the need at `path` again at the next apply.
    pub fn unhold_need(&self, path: &str) -> Result<()> {
        self.conn()
            .prepare_cached("UPDATE needs SET held = 0 WHERE path = ?1 AND held = 1")?
            .execute([path])?;
        Ok(())
    }

    pub fn clear_held(&self) -> Result<()> {
        self.conn()
            .execute("UPDATE needs SET held = 0 WHERE held = 1", [])?;
        Ok(())
    }

    /// Needs not held back whose path holds a live local file: what
    /// applying them could replace or delete (the mass-change guard counts
    /// these). Without `deletes`, tombstones do not count: a device that
    /// keeps files deleted elsewhere (D27) deletes nothing.
    pub fn needs_touching_live(&self, deletes: bool) -> Result<u64> {
        self.conn().query_row(
            &format!(
                "SELECT COUNT(*) FROM needs n JOIN files f ON f.path = n.path WHERE {TOUCHING}"
            ),
            [deletes],
            |r| r.get(0),
        )
    }

    /// The first `limit` of what [`Index::needs_touching_live`] counts,
    /// deletes first: each path, and whether the file there would go.
    pub fn list_needs_touching_live(
        &self,
        deletes: bool,
        limit: u32,
    ) -> Result<Vec<(String, bool)>> {
        self.conn()
            .prepare(&format!(
                "SELECT n.path, n.deleted FROM needs n JOIN files f ON f.path = n.path
                   WHERE {TOUCHING} ORDER BY n.deleted DESC, n.path LIMIT ?2"
            ))?
            .query_map((deletes, limit), |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }

    /// Whether a version from another device waits to be applied at `path`,
    /// or under it if it is a directory.
    pub fn pending_at_or_under(&self, path: &str) -> Result<bool> {
        self.conn()
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM needs WHERE held = 0
                   AND (path = ?1 OR (path > ?1 || '/' AND path < ?1 || '0')))",
            )?
            .query_row([path], |r| r.get(0))
    }

    pub fn need_chunks(&self, id: i64) -> Result<Vec<ChunkRef>> {
        self.get_chunks(ChunkTable::Need, id)
    }

    pub fn remove_need(&self, path: &str) -> Result<()> {
        let id: Option<i64> = self
            .conn()
            .prepare_cached("SELECT id FROM needs WHERE path = ?1")?
            .query_row([path], |r| r.get(0))
            .optional()?;
        if let Some(id) = id {
            self.delete_chunks(ChunkTable::Need, id)?;
            self.conn()
                .prepare_cached("DELETE FROM needs WHERE id = ?1")?
                .execute([id])?;
        }
        Ok(())
    }
}
