//! The cache's pack side: which chunks each logged pack holds, which
//! packs the last list showed, and the GC records (D18).

use rusqlite::params;
use syncmax_types::{ChunkId, DeviceId};

use super::{Cache, DbResult, Loc, pack_id};
use crate::layout::PackId;

impl Cache {
    pub fn add_pack(
        &self,
        id: &PackId,
        dev: &DeviceId,
        size: u64,
        chunks: &[(ChunkId, u64, u32)],
    ) -> DbResult<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO packs (id, device, size) VALUES (?1, ?2, ?3)",
            params![id.as_slice(), dev.as_bytes().as_slice(), size as i64],
        )?;
        let mut st = self.conn.prepare_cached(
            "INSERT OR IGNORE INTO pack_chunks (chunk, pack, off, len) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (c, off, len) in chunks {
            st.execute(params![
                c.as_bytes().as_slice(),
                id.as_slice(),
                *off as i64,
                *len
            ])?;
        }
        Ok(())
    }

    pub fn forget_pack(&self, id: &PackId) -> DbResult<()> {
        self.conn
            .execute("DELETE FROM packs WHERE id = ?1", [id.as_slice()])?;
        self.conn
            .execute("DELETE FROM pack_chunks WHERE pack = ?1", [id.as_slice()])?;
        self.conn
            .execute("DELETE FROM mycond WHERE pack = ?1", [id.as_slice()])?;
        Ok(())
    }

    /// Logged packs, with the device that wrote each.
    pub fn packs(&self) -> DbResult<Vec<(PackId, DeviceId)>> {
        let mut st = self.conn.prepare_cached("SELECT id, device FROM packs")?;
        let rows = st.query_map([], |r| {
            let d: Vec<u8> = r.get(1)?;
            Ok((
                pack_id(r.get(0)?),
                DeviceId::from_slice(&d).unwrap_or(DeviceId([0; 32])),
            ))
        })?;
        rows.collect()
    }

    pub fn pack_chunks(&self, id: &PackId) -> DbResult<Vec<ChunkId>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT chunk FROM pack_chunks WHERE pack = ?1 ORDER BY off")?;
        let rows = st.query_map([id.as_slice()], |r| {
            let c: Vec<u8> = r.get(0)?;
            Ok(ChunkId(c.try_into().unwrap_or([0; 32])))
        })?;
        rows.collect()
    }

    pub fn add_gone(&self, id: &PackId, at: i64) -> DbResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO gone (pack, at) VALUES (?1, ?2)",
            params![id.as_slice(), at],
        )?;
        Ok(())
    }

    pub fn gone(&self) -> DbResult<Vec<(PackId, i64)>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT pack, at FROM gone ORDER BY pack")?;
        let rows = st.query_map([], |r| Ok((pack_id(r.get(0)?), r.get(1)?)))?;
        rows.collect()
    }

    /// Forget packs deleted before `before`.
    pub fn prune_gone(&self, before: i64) -> DbResult<()> {
        self.conn
            .execute("DELETE FROM gone WHERE at < ?1", [before])?;
        Ok(())
    }

    /// Packs that `dev`'s log recorded: (id, size).
    pub fn device_packs(&self, dev: &DeviceId) -> DbResult<Vec<(PackId, u64)>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT id, size FROM packs WHERE device = ?1 ORDER BY id")?;
        let rows = st.query_map([dev.as_bytes().as_slice()], |r| {
            Ok((pack_id(r.get(0)?), r.get::<_, i64>(1)? as u64))
        })?;
        rows.collect()
    }

    /// A pack's chunks with offset and sealed length, in pack order.
    pub fn pack_locs(&self, id: &PackId) -> DbResult<Vec<(ChunkId, u64, u32)>> {
        let mut st = self.conn.prepare_cached(
            "SELECT chunk, off, len FROM pack_chunks WHERE pack = ?1 ORDER BY off",
        )?;
        let rows = st.query_map([id.as_slice()], |r| {
            let c: Vec<u8> = r.get(0)?;
            Ok((
                ChunkId(c.try_into().unwrap_or([0; 32])),
                r.get::<_, i64>(1)? as u64,
                r.get(2)?,
            ))
        })?;
        rows.collect()
    }

    /// Where a chunk sits, in packs the last list showed.
    pub fn locations(&self, id: &ChunkId) -> DbResult<Vec<Loc>> {
        let mut st = self.conn.prepare_cached(
            "SELECT pc.pack, pc.off, pc.len FROM pack_chunks pc
             JOIN listed l ON l.id = pc.pack WHERE pc.chunk = ?1",
        )?;
        let rows = st.query_map([id.as_bytes().as_slice()], |r| {
            Ok(Loc {
                pack: pack_id(r.get(0)?),
                off: r.get::<_, i64>(1)? as u64,
                len: r.get(2)?,
            })
        })?;
        rows.collect()
    }

    /// True if the chunk may be reused (D18 W1): in a listed, logged pack
    /// that no condemnation record names.
    pub fn reusable(&self, id: &ChunkId) -> DbResult<bool> {
        self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM pack_chunks pc
               JOIN listed l ON l.id = pc.pack
               JOIN packs p ON p.id = pc.pack
               WHERE pc.chunk = ?1
                 AND pc.pack NOT IN (SELECT pack FROM conds)
                 AND pc.pack NOT IN (SELECT pack FROM mycond)
                 AND pc.pack NOT IN (SELECT pack FROM gone))",
            [id.as_bytes().as_slice()],
            |r| r.get(0),
        )
    }

    pub fn set_listed(&self, ids: &[PackId]) -> DbResult<()> {
        self.conn.execute("DELETE FROM listed", [])?;
        let mut st = self
            .conn
            .prepare_cached("INSERT OR IGNORE INTO listed (id) VALUES (?1)")?;
        for id in ids {
            st.execute([id.as_slice()])?;
        }
        Ok(())
    }

    pub fn listed(&self) -> DbResult<Vec<PackId>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT id FROM listed ORDER BY id")?;
        let rows = st.query_map([], |r| Ok(pack_id(r.get(0)?)))?;
        rows.collect()
    }

    pub fn set_conds(&self, runner: &DeviceId, items: &[(PackId, i64)]) -> DbResult<()> {
        let r = runner.as_bytes().as_slice();
        self.conn
            .execute("DELETE FROM conds WHERE runner = ?1", [r])?;
        let mut st = self.conn.prepare_cached(
            "INSERT OR REPLACE INTO conds (runner, pack, since) VALUES (?1, ?2, ?3)",
        )?;
        for (p, since) in items {
            st.execute(params![r, p.as_slice(), since])?;
        }
        Ok(())
    }

    /// Packs some other device has condemned.
    pub fn condemned_by_others(&self) -> DbResult<Vec<PackId>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT DISTINCT pack FROM conds")?;
        let rows = st.query_map([], |r| Ok(pack_id(r.get(0)?)))?;
        rows.collect()
    }

    /// This device's condemnations: pack and since (None until verified).
    pub fn my_conds(&self) -> DbResult<Vec<(PackId, Option<i64>)>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT pack, since FROM mycond ORDER BY pack")?;
        let rows = st.query_map([], |r| Ok((pack_id(r.get(0)?), r.get(1)?)))?;
        rows.collect()
    }

    pub fn set_my_conds(&self, items: &[(PackId, Option<i64>)]) -> DbResult<()> {
        self.conn.execute("DELETE FROM mycond", [])?;
        let mut st = self
            .conn
            .prepare_cached("INSERT INTO mycond (pack, since) VALUES (?1, ?2)")?;
        for (p, since) in items {
            st.execute(params![p.as_slice(), since])?;
        }
        Ok(())
    }
}
