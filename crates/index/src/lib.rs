//! The SQLite index of one folder on one device (D8).
//!
//! Tables:
//! - `files`: the current entry for each path, tombstones included, with the
//!   local sequence that orders changes for peers, and the splice from the
//!   previous version so the change can travel small (D11).
//! - `file_chunks`, `history_chunks`, `need_chunks`: chunk lists, one row
//!   per chunk, so a chunk can be found by id in any local copy.
//! - `history`: replaced and deleted versions kept as whole files.
//! - `activity`: what happened to the files, for the user to read (D60).
//! - `needs`: remote versions waiting to be applied, decided when applied.
//! - `peers`: how far this device has read each peer's index.
//! - `private_base`, `base_chunks`: the version a change kept on this
//!   device started from (receive only, D27).
//!
//! All writes happen inside [`Index::tx`]; a crash rolls the open one back.

mod activity;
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

pub use activity::{ActivityQuery, ActivityRow};
pub use files::{BaseRow, Delta, FileRow, Location, Presence};
pub use history::{DEFAULT_KEEP_DAYS, HistoryRow, HistorySettings};
pub use list::FileBrief;
pub use needs::NeedRow;
pub use rusqlite::Error as DbError;

/// Rows that stand for a file, not for a folder (`syncmax_types::DIR_MARK`).
pub(crate) const NOT_MARK: &str = "substr(path, -16) != '/.syncmax-folder'";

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

/// What this device leaves out of a folder (D28). Patterns use gitignore
/// syntax; the engine compiles them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoreSettings {
    /// One pattern per entry, in order: a later pattern overrides an
    /// earlier one, as in git.
    pub patterns: Vec<String>,
    /// Also leave out the common system junk files.
    pub defaults: bool,
}

impl Default for IgnoreSettings {
    /// A new folder, or one made before D28: system junk is left out.
    fn default() -> Self {
        Self {
            patterns: Vec::new(),
            defaults: true,
        }
    }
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

    /// [`Index::tx`], on disk before it returns, so a power cut cannot
    /// undo it: for a commit that a change to the user's files relies on
    /// (D47). A plain commit may be lost then, see [`Index::open`].
    pub fn tx_durable<T, E: From<DbError>>(
        &self,
        f: impl FnOnce(&Self) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        self.conn.execute_batch("PRAGMA synchronous=FULL")?;
        let out = self.tx(f);
        self.conn.execute_batch("PRAGMA synchronous=NORMAL")?;
        out
    }

    /// Rows this connection has changed since it was opened. While it stays
    /// the same, so does what this index says: a folder's engine is the
    /// only writer of its index.
    pub fn changes(&self) -> u64 {
        self.conn.total_changes()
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

    fn setting(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()
    }

    fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn ignore_settings(&self) -> Result<IgnoreSettings> {
        let mut s = IgnoreSettings::default();
        if let Some(text) = self.setting("ignore_patterns")? {
            s.patterns = text.lines().map(str::to_string).collect();
        }
        if let Some(on) = self.setting("ignore_defaults")? {
            s.defaults = on == "1";
        }
        Ok(s)
    }

    /// Patterns cannot hold a line break: the engine refuses one before
    /// they get here.
    pub fn set_ignore_settings(&self, s: &IgnoreSettings) -> Result<()> {
        self.set_setting("ignore_patterns", &s.patterns.join("\n"))?;
        self.set_setting("ignore_defaults", if s.defaults { "1" } else { "0" })
    }

    /// The ignore settings of a stopped folder, read without changing the
    /// file. An index no D28 build opened yet has no settings table: it
    /// has the defaults.
    pub fn ignore_settings_at(path: &Path) -> Result<IgnoreSettings> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let has_table: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'settings'",
            [],
            |r| r.get(0),
        )?;
        if !has_table {
            return Ok(IgnoreSettings::default());
        }
        Self { conn }.ignore_settings()
    }

    /// How much history this device keeps for the folder (D31).
    pub fn history_settings(&self) -> Result<HistorySettings> {
        let mut s = HistorySettings::default();
        if let Some(text) = self.setting("history_keep_days")? {
            s.keep_days = match text.as_str() {
                "forever" => None,
                n => Some(n.parse().map_err(|_| DbError::InvalidQuery)?),
            };
        }
        if let Some(text) = self.setting("history_max_bytes")? {
            s.max_bytes = match text.as_str() {
                "" => None,
                n => Some(n.parse().map_err(|_| DbError::InvalidQuery)?),
            };
        }
        Ok(s)
    }

    pub fn set_history_settings(&self, s: &HistorySettings) -> Result<()> {
        self.set_setting(
            "history_keep_days",
            &s.keep_days.map_or("forever".into(), |d| d.to_string()),
        )?;
        self.set_setting(
            "history_max_bytes",
            &s.max_bytes.map_or(String::new(), |b| b.to_string()),
        )
    }

    /// The history settings of a stopped folder, and how many versions it
    /// keeps in how many bytes, read without changing the file.
    pub fn history_status_at(path: &Path) -> Result<(HistorySettings, u64, u64)> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let has_settings: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'settings'",
            [],
            |r| r.get(0),
        )?;
        let ix = Self { conn };
        ix.tx(|ix| {
            let s = if has_settings {
                ix.history_settings()?
            } else {
                HistorySettings::default()
            };
            let (count, bytes) = ix.history_count_bytes()?;
            Ok((s, count, bytes))
        })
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
            .replace(",\n    absent INTEGER NOT NULL DEFAULT 0", "")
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

    #[test]
    fn an_older_syncmax_cannot_delete_a_file_removed_from_this_device() {
        let ix = Index::open_memory("absent-trigger-test").unwrap();
        let e = syncmax_types::Entry {
            path: "a".into(),
            size: 1,
            mtime: 1,
            version: Default::default(),
            deleted: false,
            origin: DeviceId([1; 32]),
            list_hash: [1; 32],
            chunk_count: 0,
        };
        ix.put_file(&e, None, None, &[]).unwrap();
        ix.set_presence("a", Presence::Removed).unwrap();
        // What 0.2.16 runs for a file its scan does not find: it knows no
        // `absent` column.
        let old = ix
            .conn
            .execute("UPDATE files SET deleted = 1 WHERE path = 'a'", []);
        assert!(old.unwrap_err().to_string().contains("not deleted"));
        // A newer version keeps the mark; a delete elsewhere ends it.
        ix.put_file(&e, None, None, &[]).unwrap();
        assert_eq!(
            ix.get_file("a").unwrap().unwrap().presence,
            Presence::Removed
        );
        assert!(ix.any_absent("a").unwrap());
        let gone = syncmax_types::Entry { deleted: true, ..e };
        ix.put_file(&gone, None, None, &[]).unwrap();
        assert_eq!(ix.get_file("a").unwrap().unwrap().presence, Presence::Here);
    }

    #[test]
    fn ignore_settings_default_to_junk_only_and_round_trip() {
        let ix = Index::open_memory("ignore-settings-test").unwrap();
        assert_eq!(ix.ignore_settings().unwrap(), IgnoreSettings::default());
        let s = IgnoreSettings {
            patterns: vec!["node_modules/".into(), "*.tmp".into(), "123".into()],
            defaults: false,
        };
        ix.set_ignore_settings(&s).unwrap();
        assert_eq!(ix.ignore_settings().unwrap(), s);
    }

    #[test]
    fn a_stopped_index_without_a_settings_table_reads_the_defaults() {
        let tmp = std::env::temp_dir().join(format!("syncmax-ix-{}.db", std::process::id()));
        let conn = Connection::open(&tmp).unwrap();
        conn.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL)")
            .unwrap();
        drop(conn);
        let s = Index::ignore_settings_at(&tmp).unwrap();
        std::fs::remove_file(&tmp).unwrap();
        assert_eq!(s, IgnoreSettings::default());
    }
}
