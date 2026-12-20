//! Row encodings shared by the tables.

use rusqlite::{Row, params};
use syncmax_types::{ChunkId, ChunkRef, DeviceId, Entry, VersionVector};

use crate::{Index, Result};

/// Version vector as n x (32-byte device id, u64 little-endian counter).
pub fn encode_vv(v: &VersionVector) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.pairs().len() * 40);
    for (d, c) in v.pairs() {
        out.extend_from_slice(d.as_bytes());
        out.extend_from_slice(&c.to_le_bytes());
    }
    out
}

pub fn decode_vv(b: &[u8]) -> VersionVector {
    VersionVector::from_pairs(b.as_chunks::<40>().0.iter().map(|p| {
        let (device, counter) = p.split_at(32);
        (
            DeviceId::from_slice(device).expect("32 bytes"),
            u64::from_le_bytes(counter.try_into().expect("8 bytes")),
        )
    }))
}

pub fn blob32(row: &Row, i: usize) -> Result<[u8; 32]> {
    let v: Vec<u8> = row.get(i)?;
    v.try_into().map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(
            i,
            rusqlite::types::Type::Blob,
            "expected 32 bytes".into(),
        )
    })
}

/// Reads columns path, size, mtime, version, deleted, origin, list_hash,
/// chunk_count starting at `at`.
pub fn entry_at(row: &Row, at: usize) -> Result<Entry> {
    let version: Vec<u8> = row.get(at + 3)?;
    Ok(Entry {
        path: row.get(at)?,
        size: row.get(at + 1)?,
        mtime: row.get(at + 2)?,
        version: decode_vv(&version),
        deleted: row.get(at + 4)?,
        origin: DeviceId(blob32(row, at + 5)?),
        list_hash: blob32(row, at + 6)?,
        chunk_count: row.get(at + 7)?,
    })
}

pub const ENTRY_COLS: &str = "path, size, mtime, version, deleted, origin, list_hash, chunk_count";

/// The tables that hold chunk lists.
#[derive(Clone, Copy)]
pub enum ChunkTable {
    File,
    History,
    Need,
    Base,
}

impl ChunkTable {
    fn name(self) -> &'static str {
        match self {
            Self::File => "file_chunks",
            Self::History => "history_chunks",
            Self::Need => "need_chunks",
            Self::Base => "base_chunks",
        }
    }
}

impl Index {
    pub(crate) fn put_chunks(&self, t: ChunkTable, owner: i64, chunks: &[ChunkRef]) -> Result<()> {
        self.delete_chunks(t, owner)?;
        let sql = format!(
            "INSERT INTO {} (owner, idx, id, len, off) VALUES (?1, ?2, ?3, ?4, ?5)",
            t.name()
        );
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let mut off = 0u64;
        for (i, c) in chunks.iter().enumerate() {
            stmt.execute(params![
                owner,
                i as i64,
                c.id.as_bytes().as_slice(),
                c.len,
                off
            ])?;
            off += u64::from(c.len);
        }
        Ok(())
    }

    pub(crate) fn delete_chunks(&self, t: ChunkTable, owner: i64) -> Result<()> {
        let sql = format!("DELETE FROM {} WHERE owner = ?1", t.name());
        self.conn().prepare_cached(&sql)?.execute([owner])?;
        Ok(())
    }

    pub(crate) fn get_chunks(&self, t: ChunkTable, owner: i64) -> Result<Vec<ChunkRef>> {
        let sql = format!(
            "SELECT id, len FROM {} WHERE owner = ?1 ORDER BY idx",
            t.name()
        );
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let rows = stmt.query_map([owner], |r| {
            Ok(ChunkRef {
                id: ChunkId(blob32(r, 0)?),
                len: r.get(1)?,
            })
        })?;
        rows.collect()
    }
}
