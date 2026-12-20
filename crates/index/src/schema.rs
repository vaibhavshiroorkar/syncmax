//! Schema version 2. An index made by version 1 gets the columns version
//! 2 added through [`MIGRATE`] when it opens.

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
-- Text settings of this device for the folder (ignore patterns, D28).
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE IF NOT EXISTS files (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    version BLOB NOT NULL,
    deleted INTEGER NOT NULL,
    origin BLOB NOT NULL,
    list_hash BLOB NOT NULL,
    chunk_count INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    source BLOB,
    base_path TEXT,
    base_hash BLOB,
    sp_start INTEGER,
    sp_removed INTEGER,
    sp_added INTEGER,
    private INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS files_seq ON files (seq);
CREATE INDEX IF NOT EXISTS files_hash ON files (list_hash);
-- For the Windows case-twin check (rule 7): `path = ? COLLATE NOCASE`.
CREATE INDEX IF NOT EXISTS files_path_nocase ON files (path COLLATE NOCASE);

CREATE TABLE IF NOT EXISTS file_chunks (
    owner INTEGER NOT NULL, idx INTEGER NOT NULL, id BLOB NOT NULL,
    len INTEGER NOT NULL, off INTEGER NOT NULL,
    PRIMARY KEY (owner, idx)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS file_chunks_id ON file_chunks (id);

CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL,
    stored TEXT NOT NULL,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    version BLOB NOT NULL,
    origin BLOB NOT NULL,
    list_hash BLOB NOT NULL,
    chunk_count INTEGER NOT NULL,
    stored_at INTEGER NOT NULL,
    reason TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS history_hash ON history (list_hash);

CREATE TABLE IF NOT EXISTS history_chunks (
    owner INTEGER NOT NULL, idx INTEGER NOT NULL, id BLOB NOT NULL,
    len INTEGER NOT NULL, off INTEGER NOT NULL,
    PRIMARY KEY (owner, idx)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS history_chunks_id ON history_chunks (id);

CREATE TABLE IF NOT EXISTS needs (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    peer BLOB NOT NULL,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    version BLOB NOT NULL,
    deleted INTEGER NOT NULL,
    origin BLOB NOT NULL,
    list_hash BLOB NOT NULL,
    chunk_count INTEGER NOT NULL,
    has_list INTEGER NOT NULL,
    base_path TEXT,
    base_hash BLOB,
    sp_start INTEGER,
    sp_removed INTEGER,
    sp_added INTEGER,
    held INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS need_chunks (
    owner INTEGER NOT NULL, idx INTEGER NOT NULL, id BLOB NOT NULL,
    len INTEGER NOT NULL, off INTEGER NOT NULL,
    PRIMARY KEY (owner, idx)) WITHOUT ROWID;

-- The version a private row (a change kept here, D27) started from, so
-- undo can bring it back.
CREATE TABLE IF NOT EXISTS private_base (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    version BLOB NOT NULL,
    deleted INTEGER NOT NULL,
    origin BLOB NOT NULL,
    list_hash BLOB NOT NULL,
    chunk_count INTEGER NOT NULL,
    source BLOB
);

CREATE TABLE IF NOT EXISTS base_chunks (
    owner INTEGER NOT NULL, idx INTEGER NOT NULL, id BLOB NOT NULL,
    len INTEGER NOT NULL, off INTEGER NOT NULL,
    PRIMARY KEY (owner, idx)) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS peers (
    device BLOB PRIMARY KEY,
    index_id INTEGER NOT NULL,
    recv_seq INTEGER NOT NULL
);
";

/// Columns version 2 added, as (table, column, definition).
pub const MIGRATE: [(&str, &str, &str); 2] = [
    ("files", "private", "INTEGER NOT NULL DEFAULT 0"),
    ("needs", "held", "INTEGER NOT NULL DEFAULT 0"),
];

/// Indexes on version 2 columns: made after [`MIGRATE`].
pub const INDEXES_V2: &str = "
-- Status counts private rows several times a second.
CREATE INDEX IF NOT EXISTS files_private ON files (path) WHERE private = 1;
";
