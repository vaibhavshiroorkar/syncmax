//! Packs: many sealed chunks in one object of about 8 MiB, then a sealed
//! index of them, then the index's length (4 bytes, little endian).
//!
//! ```text
//! sealed chunk 0 | sealed chunk 1 | ... | sealed PackIndex | u32 index length
//! ```
//!
//! Each chunk is sealed on its own, so one chunk is one range read.

use prost::Message;
use rand::RngCore;
use syncmax_types::ChunkId;

use crate::format::{PackChunk, PackIndex, PackRec};
use crate::layout::{PackId, hex};
use crate::seal::{Bad, DataKey, SEAL_OVERHEAD, bad};

/// Close a pack once it holds this many bytes (restic's size, A).
pub const PACK_TARGET: usize = 8 << 20;

fn index_aad(id: &PackId) -> Vec<u8> {
    [b"syncmax pack index v1\0".as_slice(), id].concat()
}

pub struct PackBuilder {
    pub id: PackId,
    buf: Vec<u8>,
    chunks: Vec<PackChunk>,
}

impl PackBuilder {
    pub fn new(rng: &mut impl RngCore) -> Self {
        let mut id = [0u8; 16];
        rng.fill_bytes(&mut id);
        Self {
            id,
            buf: Vec::new(),
            chunks: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    pub fn has(&self, id: &ChunkId) -> bool {
        self.chunks.iter().any(|c| c.id == id.as_bytes())
    }

    pub fn add(&mut self, key: &DataKey, rng: &mut impl RngCore, id: &ChunkId, data: &[u8]) {
        let blob = key.seal_chunk(rng, id, data);
        self.chunks.push(PackChunk {
            id: id.as_bytes().to_vec(),
            off: self.buf.len() as u64,
            len: blob.len() as u32,
        });
        self.buf.extend_from_slice(&blob);
    }

    /// The pack's bytes and its record for the log.
    pub fn finish(mut self, key: &DataKey, rng: &mut impl RngCore) -> (Vec<u8>, PackRec) {
        let index = PackIndex {
            chunks: self.chunks.clone(),
        }
        .encode_to_vec();
        let sealed = key.seal(rng, &index_aad(&self.id), &index);
        self.buf.extend_from_slice(&sealed);
        self.buf
            .extend_from_slice(&(sealed.len() as u32).to_le_bytes());
        let rec = PackRec {
            id: self.id.to_vec(),
            size: self.buf.len() as u64,
            chunks: self.chunks,
        };
        (self.buf, rec)
    }
}

/// Read a whole pack's own index, for a pack no log describes.
pub fn read_index(key: &DataKey, id: &PackId, pack: &[u8]) -> Result<Vec<PackChunk>, Bad> {
    let n = pack.len();
    if n < 4 {
        return Err(bad(format!("pack {} too short", hex(id))));
    }
    let len = u32::from_le_bytes(pack[n - 4..].try_into().expect("4 bytes")) as usize;
    let start = (n - 4)
        .checked_sub(len)
        .ok_or_else(|| bad(format!("pack {} index length", hex(id))))?;
    let plain = key.open(&index_aad(id), &pack[start..n - 4])?;
    let idx = PackIndex::decode(plain.as_slice()).map_err(|e| bad(format!("pack index: {e}")))?;
    for c in &idx.chunks {
        let end = c.off.checked_add(u64::from(c.len));
        if end.is_none_or(|e| e > start as u64) || (c.len as usize) < SEAL_OVERHEAD {
            return Err(bad(format!("pack {} index points outside", hex(id))));
        }
    }
    Ok(idx.chunks)
}

/// Open one sealed chunk and check it is the chunk asked for: the AEAD
/// binds the id, and the chunk key check binds the content.
pub fn open_chunk(
    key: &DataKey,
    chunk_key: &syncmax_chunker::ChunkKey,
    id: &ChunkId,
    blob: &[u8],
) -> Result<Vec<u8>, Bad> {
    let data = key.open_chunk(id, blob)?;
    if !chunk_key.verify(id, &data) {
        return Err(bad("chunk does not match its id"));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use syncmax_chunker::ChunkKey;
    use syncmax_crypto::FolderKey;

    #[test]
    fn a_pack_holds_its_chunks_and_its_own_index() {
        let mut rng = StdRng::seed_from_u64(5);
        let key = DataKey::from_folder(&FolderKey([1; 32]));
        let ck = ChunkKey([2; 32]);
        let datas: Vec<Vec<u8>> = (0..5u8).map(|i| vec![i; 1000 + i as usize]).collect();
        let mut b = PackBuilder::new(&mut rng);
        for d in &datas {
            b.add(&key, &mut rng, &ck.id_of(d), d);
        }
        assert!(b.has(&ck.id_of(&datas[2])));
        let id = b.id;
        let (bytes, rec) = b.finish(&key, &mut rng);
        assert_eq!(rec.size, bytes.len() as u64);
        let idx = read_index(&key, &id, &bytes).unwrap();
        assert_eq!(idx, rec.chunks);
        for (c, d) in idx.iter().zip(&datas) {
            let blob = &bytes[c.off as usize..(c.off + u64::from(c.len)) as usize];
            let cid = ChunkId(c.id.clone().try_into().unwrap());
            assert_eq!(&open_chunk(&key, &ck, &cid, blob).unwrap(), d);
            // The right blob under another id fails.
            assert!(open_chunk(&key, &ck, &ck.id_of(b"other"), blob).is_err());
        }
        assert!(
            read_index(&key, &[0; 16], &bytes).is_err(),
            "bound to its id"
        );
        assert!(read_index(&key, &id, &bytes[..bytes.len() - 1]).is_err());
        assert!(read_index(&key, &id, &bytes[..3]).is_err());
    }
}
