//! Schema version 1. Index migrations run at start once there is a v2.

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);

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
    sp_added INTEGER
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
    sp_added INTEGER
);

CREATE TABLE IF NOT EXISTS need_chunks (
    owner INTEGER NOT NULL, idx INTEGER NOT NULL, id BLOB NOT NULL,
    len INTEGER NOT NULL, off INTEGER NOT NULL,
    PRIMARY KEY (owner, idx)) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS peers (
    device BLOB PRIMARY KEY,
    index_id INTEGER NOT NULL,
    recv_seq INTEGER NOT NULL
);
";
