//! What one device has read from one cloud store for one folder, kept in
//! SQLite so a restart does not download the logs again. Losing the cache
//! loses nothing: everything in it can be read from the store again.
//!
//! - `entries`: every member device's latest state, one row per (device,
//!   path), with its full chunk list; `mseq` orders them for the engine.
//! - `packs`, `pack_chunks`: which chunks each logged pack holds.
//! - `listed`: packs the last list showed. `conds`: other devices' GC
//!   condemnations as last read; `mycond`: this device's (D18 G5).
//! - `pending`: this device's entries waiting for another upload try.
//! - `gone`: packs this device's GC deleted, kept on its record (D18 G6).

use rusqlite::{Connection, OptionalExtension, params};
use syncmax_types::DeviceId;

use crate::layout::PackId;

mod packs;

pub use rusqlite::Error as DbError;
pub type DbResult<T> = std::result::Result<T, DbError>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS tips (
    device BLOB PRIMARY KEY, n INTEGER NOT NULL, hash BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS entries (
    device BLOB NOT NULL, path TEXT NOT NULL, mseq INTEGER NOT NULL,
    list_hash BLOB NOT NULL, deleted INTEGER NOT NULL, wire BLOB NOT NULL,
    PRIMARY KEY (device, path));
CREATE INDEX IF NOT EXISTS entries_mseq ON entries (mseq);
CREATE INDEX IF NOT EXISTS entries_hash ON entries (list_hash);
CREATE TABLE IF NOT EXISTS packs (
    id BLOB PRIMARY KEY, device BLOB NOT NULL, size INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS pack_chunks (
    chunk BLOB NOT NULL, pack BLOB NOT NULL, off INTEGER NOT NULL, len INTEGER NOT NULL,
    PRIMARY KEY (chunk, pack)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS pack_chunks_pack ON pack_chunks (pack);
CREATE TABLE IF NOT EXISTS listed (id BLOB PRIMARY KEY);
CREATE TABLE IF NOT EXISTS conds (
    runner BLOB NOT NULL, pack BLOB NOT NULL, since INTEGER NOT NULL,
    PRIMARY KEY (runner, pack));
CREATE TABLE IF NOT EXISTS mycond (pack BLOB PRIMARY KEY, since INTEGER);
CREATE TABLE IF NOT EXISTS pending (path TEXT PRIMARY KEY, wire BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS gone (pack BLOB PRIMARY KEY, at INTEGER NOT NULL);
";

/// Where a chunk can be read: pack, offset and sealed length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loc {
    pub pack: PackId,
    pub off: u64,
    pub len: u32,
}

pub struct Cache {
    conn: Connection,
}

fn pack_id(b: Vec<u8>) -> PackId {
    b.try_into().unwrap_or([0; 16])
}

impl Cache {
    pub fn open(path: &std::path::Path) -> DbResult<Self> {
        Self::init(Connection::open(path)?)
    }

    /// A named in-memory cache; it lives while any connection to `name`
    /// is open, so the simulator can keep it across a simulated crash.
    pub fn open_memory(name: &str) -> DbResult<Self> {
        let uri = format!("file:{name}?mode=memory&cache=shared");
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
            | rusqlite::OpenFlags::SQLITE_OPEN_URI;
        Self::init(Connection::open_with_flags(uri, flags)?)
    }

    fn init(conn: Connection) -> DbResult<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// Run `f` in one transaction.
    pub fn tx<T, E: From<DbError>>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        match f(self) {
            Ok(v) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                self.conn.execute_batch("ROLLBACK")?;
                Err(e)
            }
        }
    }

    pub fn meta(&self, key: &str) -> DbResult<Option<i64>> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()
    }

    pub fn set_meta(&self, key: &str, v: i64) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, v],
        )?;
        Ok(())
    }

    pub fn tip(&self, dev: &DeviceId) -> DbResult<Option<(u64, [u8; 32])>> {
        self.conn
            .query_row(
                "SELECT n, hash FROM tips WHERE device = ?1",
                [dev.as_bytes().as_slice()],
                |r| {
                    let h: Vec<u8> = r.get(1)?;
                    Ok((r.get::<_, i64>(0)? as u64, h.try_into().unwrap_or([0; 32])))
                },
            )
            .optional()
    }

    pub fn set_tip(&self, dev: &DeviceId, n: u64, hash: &[u8; 32]) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO tips (device, n, hash) VALUES (?1, ?2, ?3)
             ON CONFLICT (device) DO UPDATE SET n = excluded.n, hash = excluded.hash",
            params![dev.as_bytes().as_slice(), n as i64, hash.as_slice()],
        )?;
        Ok(())
    }

    fn next_mseq(&self) -> DbResult<i64> {
        let n = self.meta("mseq")?.unwrap_or(0) + 1;
        self.set_meta("mseq", n)?;
        Ok(n)
    }

    /// Record `dev`'s latest version of a path. `wire` holds the full list.
    pub fn put_entry(
        &self,
        dev: &DeviceId,
        path: &str,
        list_hash: &[u8; 32],
        deleted: bool,
        wire: &[u8],
    ) -> DbResult<()> {
        let mseq = self.next_mseq()?;
        self.conn.execute(
            "INSERT INTO entries (device, path, mseq, list_hash, deleted, wire)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (device, path) DO UPDATE SET mseq = excluded.mseq,
               list_hash = excluded.list_hash, deleted = excluded.deleted, wire = excluded.wire",
            params![
                dev.as_bytes().as_slice(),
                path,
                mseq,
                list_hash.as_slice(),
                deleted,
                wire
            ],
        )?;
        Ok(())
    }

    /// Drop all of `dev`'s entries (before a snapshot replaces them).
    pub fn clear_device(&self, dev: &DeviceId) -> DbResult<()> {
        self.conn.execute(
            "DELETE FROM entries WHERE device = ?1",
            [dev.as_bytes().as_slice()],
        )?;
        Ok(())
    }

    pub fn entry(&self, dev: &DeviceId, path: &str) -> DbResult<Option<Vec<u8>>> {
        self.conn
            .query_row(
                "SELECT wire FROM entries WHERE device = ?1 AND path = ?2",
                params![dev.as_bytes().as_slice(), path],
                |r| r.get(0),
            )
            .optional()
    }

    /// Any entry, of any device, with this list hash.
    pub fn entry_by_hash(&self, hash: &[u8; 32]) -> DbResult<Option<Vec<u8>>> {
        self.conn
            .query_row(
                "SELECT wire FROM entries WHERE list_hash = ?1 AND deleted = 0 LIMIT 1",
                [hash.as_slice()],
                |r| r.get(0),
            )
            .optional()
    }

    /// Entries after `mseq`, oldest first: (mseq, device, wire).
    pub fn entries_since(
        &self,
        mseq: u64,
        limit: usize,
    ) -> DbResult<Vec<(u64, DeviceId, Vec<u8>)>> {
        let mut st = self.conn.prepare_cached(
            "SELECT mseq, device, wire FROM entries WHERE mseq > ?1 ORDER BY mseq LIMIT ?2",
        )?;
        let rows = st.query_map(params![mseq as i64, limit as i64], |r| {
            let d: Vec<u8> = r.get(1)?;
            Ok((
                r.get::<_, i64>(0)? as u64,
                DeviceId::from_slice(&d).unwrap_or(DeviceId([0; 32])),
                r.get(2)?,
            ))
        })?;
        rows.collect()
    }

    /// Every entry's wire bytes, for the GC mark.
    pub fn for_each_entry(&self, mut f: impl FnMut(&DeviceId, &[u8])) -> DbResult<()> {
        let mut st = self
            .conn
            .prepare_cached("SELECT device, wire FROM entries WHERE deleted = 0")?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let d: Vec<u8> = r.get(0)?;
            let w: Vec<u8> = r.get(1)?;
            f(&DeviceId::from_slice(&d).unwrap_or(DeviceId([0; 32])), &w);
        }
        Ok(())
    }

    pub fn set_pending(&self, path: &str, wire: &[u8]) -> DbResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO pending (path, wire) VALUES (?1, ?2)",
            params![path, wire],
        )?;
        Ok(())
    }

    pub fn clear_pending(&self, path: &str) -> DbResult<()> {
        self.conn
            .execute("DELETE FROM pending WHERE path = ?1", [path])?;
        Ok(())
    }

    pub fn pending(&self) -> DbResult<Vec<Vec<u8>>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT wire FROM pending ORDER BY path")?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect()
    }

    pub fn has_pending(&self) -> DbResult<bool> {
        self.conn
            .query_row("SELECT EXISTS (SELECT 1 FROM pending)", [], |r| r.get(0))
    }

    /// Every entry of `dev`, deleted ones too, as wire bytes.
    pub fn device_entries(&self, dev: &DeviceId) -> DbResult<Vec<Vec<u8>>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT wire FROM entries WHERE device = ?1 ORDER BY mseq")?;
        let rows = st.query_map([dev.as_bytes().as_slice()], |r| r.get(0))?;
        rows.collect()
    }
}
