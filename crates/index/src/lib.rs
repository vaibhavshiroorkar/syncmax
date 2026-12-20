//! The SQLite index of one folder on one device (D8).
//!
//! Tables:
//! - `files`: the current entry for each path, tombstones included, with the
//!   local sequence that orders changes for peers, and the splice from the
//!   previous version so the change can travel small (D11).
//! - `file_chunks`, `history_chunks`, `need_chunks`: chunk lists, one row
//!   per chunk, so a chunk can be found by id in any local copy.
//! - `history`: replaced and deleted versions kept as whole files.
//! - `needs`: remote versions waiting to be applied, decided when applied.
//! - `peers`: how far this device has read each peer's index.
//! - `private_base`, `base_chunks`: the version a change kept on this
//!   device started from (receive only, D27).
//!
//! All writes happen inside [`Index::tx`]; a crash rolls the open one back.

mod codec;
mod files;
mod history;
mod list;
mod needs;
mod schema;

use std::path::Path;

use rand::Rng;
use rusqlite::{Connection, OptionalExtension, params};
use syncmax_types::DeviceId;

pub use files::{BaseRow, Delta, FileRow, Location};
pub use history::HistoryRow;
pub use needs::NeedRow;
pub use rusqlite::Error as DbError;

pub type Result<T> = std::result::Result<T, DbError>;

/// Which way changes travel for a folder on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// Changes made here go out; changes from others come in.
    #[default]
    TwoWay,
    /// Changes made here go out; changes from others are not applied.
    SendOnly,
    /// Changes from others come in; changes made here stay here.
    /// `keep_deleted`: a delete from another device leaves this copy.
    ReceiveOnly { keep_deleted: bool },
}

pub struct Index {
    conn: Connection,
}

impl Index {
    /// Open or create the index file.
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        // WAL with synchronous=NORMAL survives a process crash; a power cut
        // may lose the last commits, which the next scan repairs.
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        Self::init(conn)
    }

    /// A named in-memory index. It lives while any connection to the same
    /// name is open, so the simulator can "crash" an engine and reopen it.
    pub fn open_memory(name: &str) -> Result<Self> {
        let uri = format!("file:{name}?mode=memory&cache=shared");
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
            | rusqlite::OpenFlags::SQLITE_OPEN_URI;
        Self::init(Connection::open_with_flags(uri, flags)?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.execute_batch(schema::SCHEMA)?;
        let ix = Self { conn };
        ix.migrate()?;
        if ix.meta_u64("index_id")?.is_none() {
            ix.set_meta_u64("index_id", rand::rng().random::<u64>() >> 1)?;
            ix.set_meta_u64("seq", 0)?;
        }
        Ok(ix)
    }

    /// Add the columns a version 1 index lacks.
    fn migrate(&self) -> Result<()> {
        for (table, column, def) in schema::MIGRATE {
            let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
            let names: Vec<String> = stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .collect::<Result<_>>()?;
            if !names.iter().any(|n| n == column) {
                self.conn
                    .execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {def}"))?;
            }
        }
        self.conn.execute_batch(schema::INDEXES_V2)
    }

    /// Run `f` in one transaction: commit on Ok, roll back on Err.
    pub fn tx<T, E: From<DbError>>(
        &self,
        f: impl FnOnce(&Self) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let tx = self.conn.unchecked_transaction()?;
        let out = f(self)?;
        tx.commit()?;
        Ok(out)
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    fn meta_u64(&self, key: &str) -> Result<Option<u64>> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()
    }

    fn set_meta_u64(&self, key: &str, value: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn direction(&self) -> Result<Direction> {
        Ok(match self.meta_u64("direction")?.unwrap_or(0) {
            0 => Direction::TwoWay,
            1 => Direction::SendOnly,
            2 => Direction::ReceiveOnly {
                keep_deleted: false,
            },
            3 => Direction::ReceiveOnly { keep_deleted: true },
            _ => return Err(DbError::InvalidQuery),
        })
    }

    pub fn set_direction(&self, mode: Direction) -> Result<()> {
        self.set_meta_u64(
            "direction",
            match mode {
                Direction::TwoWay => 0,
                Direction::SendOnly => 1,
                Direction::ReceiveOnly {
                    keep_deleted: false,
                } => 2,
                Direction::ReceiveOnly { keep_deleted: true } => 3,
            },
        )
    }

    /// Read settings even when the daemon has stopped. Older indexes
    /// have no direction key and need no migration for this query.
    pub fn direction_status(path: &Path) -> Result<(Direction, u64, u64)> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let ix = Self { conn };
        ix.tx(|ix| {
            let mode = ix.direction()?;
            Ok(match mode {
                Direction::TwoWay => (mode, 0, 0),
                Direction::SendOnly => (mode, ix.need_count()?, 0),
                Direction::ReceiveOnly { .. } => (mode, ix.held_count()?, ix.private_count()?),
            })
        })
    }

    /// Random id of this index. Peers compare it to notice a reset index,
    /// whose sequence numbers start again from zero.
    pub fn index_id(&self) -> Result<u64> {
        Ok(self.meta_u64("index_id")?.unwrap_or(0))
    }

    /// Highest local sequence handed out so far.
    pub fn local_seq(&self) -> Result<u64> {
        Ok(self.meta_u64("seq")?.unwrap_or(0))
    }

    pub(crate) fn next_seq(&self) -> Result<u64> {
        let next = self.local_seq()? + 1;
        self.set_meta_u64("seq", next)?;
        Ok(next)
    }

    /// (peer's index id, last sequence received from it).
    pub fn peer_progress(&self, peer: &DeviceId) -> Result<Option<(u64, u64)>> {
        self.conn
            .query_row(
                "SELECT index_id, recv_seq FROM peers WHERE device = ?1",
                [peer.as_bytes().as_slice()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
    }

    pub fn set_peer_progress(&self, peer: &DeviceId, index_id: u64, seq: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO peers (device, index_id, recv_seq) VALUES (?1, ?2, ?3)
             ON CONFLICT(device) DO UPDATE SET index_id = excluded.index_id,
                                               recv_seq = excluded.recv_seq",
            params![peer.as_bytes().as_slice(), index_id, seq],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_indexes_gain_direction_columns_without_resetting_progress() {
        let conn = Connection::open_in_memory().unwrap();
        let old = schema::SCHEMA
            .replace(",\n    private INTEGER NOT NULL DEFAULT 0", "")
            .replace(",\n    held INTEGER NOT NULL DEFAULT 0", "");
        conn.execute_batch(&old).unwrap();
        conn.execute_batch("INSERT INTO meta VALUES ('index_id',7),('seq',42)")
            .unwrap();
        let ix = Index::init(conn).unwrap();
        assert_eq!(ix.direction().unwrap(), Direction::TwoWay);
        assert_eq!(ix.index_id().unwrap(), 7);
        assert_eq!(ix.local_seq().unwrap(), 42);
        assert_eq!(ix.private_count().unwrap(), 0);
        assert_eq!(ix.held_count().unwrap(), 0);
        ix.migrate().unwrap();
    }
}
