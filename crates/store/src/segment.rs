//! Log segments and snapshots as stored objects: a `Segment` message,
//! sealed and signed at its path. Segments form a chain: each names the
//! hash of the stored bytes of the one before, so a store that drops,
//! swaps or rolls back segments breaks the chain and readers stop there.

use prost::Message;
use rand::RngCore;
use syncmax_crypto::DeviceKey;
use syncmax_types::{DeviceId, FolderId};

use crate::format::Segment;
use crate::layout::{Layout, LogKind};
use crate::seal::{Bad, DataKey, bad};

/// The chain hash of a stored segment: BLAKE3 of its stored bytes.
pub fn chain_hash(stored: &[u8]) -> [u8; 32] {
    *blake3::hash(stored).as_bytes()
}

/// Seal and sign `seg` for its place in the layout.
pub fn encode(
    key: &DataKey,
    dev: &DeviceKey,
    rng: &mut impl RngCore,
    layout: &Layout,
    seg: &Segment,
) -> Vec<u8> {
    let kind = if seg.snapshot {
        LogKind::Snap
    } else {
        LogKind::Seg
    };
    let path = layout.log(&dev.id(), seg.n, kind);
    key.seal_signed(rng, dev, &path, &seg.encode_to_vec())
}

/// Open the object stored at `path`, which `layout.parse_log` gave as
/// (`dev`, `n`, `kind`), and check it says what its name says.
pub fn decode(
    key: &DataKey,
    layout: &Layout,
    folder: &FolderId,
    path: &str,
    stored: &[u8],
) -> Result<Segment, Bad> {
    let (dev, n, kind) = layout
        .parse_log(path)
        .ok_or_else(|| bad(format!("{path}: not a log name")))?;
    let plain = key.open_signed(&dev, path, stored)?;
    let seg = Segment::decode(plain.as_slice()).map_err(|e| bad(format!("{path}: {e}")))?;
    let fits = seg.folder == folder.as_bytes()
        && seg.device == dev.as_bytes()
        && seg.n == n
        && seg.snapshot == (kind == LogKind::Snap)
        && seg.prev.len() == 32
        && n >= 1;
    if !fits {
        return Err(bad(format!("{path}: header does not match its name")));
    }
    Ok(seg)
}

pub fn device_of(seg: &Segment) -> Option<DeviceId> {
    DeviceId::from_slice(&seg.device)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use syncmax_crypto::FolderKey;

    fn seg(dev: &DeviceKey, folder: &FolderId, n: u64, snapshot: bool) -> Segment {
        Segment {
            folder: folder.as_bytes().to_vec(),
            device: dev.id().as_bytes().to_vec(),
            n,
            prev: vec![0; 32],
            index_id: 7,
            upto: 9,
            written_at: 1,
            packs: Vec::new(),
            entries: Vec::new(),
            snapshot,
        }
    }

    #[test]
    fn segments_decode_only_where_they_belong() {
        let mut rng = StdRng::seed_from_u64(1);
        let key = DataKey::from_folder(&FolderKey([1; 32]));
        let folder = FolderId([2; 16]);
        let layout = Layout::new(&folder);
        let dev = DeviceKey::from_bytes(&[3; 32]);
        let other = DeviceKey::from_bytes(&[4; 32]);
        let s = seg(&dev, &folder, 5, false);
        let bytes = encode(&key, &dev, &mut rng, &layout, &s);
        let path = layout.log(&dev.id(), 5, LogKind::Seg);
        assert_eq!(decode(&key, &layout, &folder, &path, &bytes).unwrap(), s);

        // Moved to another number, another device, or made a snapshot.
        for wrong in [
            layout.log(&dev.id(), 6, LogKind::Seg),
            layout.log(&other.id(), 5, LogKind::Seg),
            layout.log(&dev.id(), 5, LogKind::Snap),
        ] {
            assert!(decode(&key, &layout, &folder, &wrong, &bytes).is_err());
        }
        // Tampered or truncated.
        let mut t = bytes.clone();
        t[50] ^= 1;
        assert!(decode(&key, &layout, &folder, &path, &t).is_err());
        assert!(decode(&key, &layout, &folder, &path, &bytes[..bytes.len() - 1]).is_err());
        assert!(decode(&key, &layout, &folder, &path, &bytes[..20]).is_err());
        // Signed by its device but naming another folder inside.
        let lie = seg(&dev, &FolderId([9; 16]), 5, false);
        let lie = encode(&key, &dev, &mut rng, &layout, &lie);
        assert!(decode(&key, &layout, &folder, &path, &lie).is_err());
        // Snapshots round trip at their own name.
        let snap = seg(&dev, &folder, 5, true);
        let sb = encode(&key, &dev, &mut rng, &layout, &snap);
        let sp = layout.log(&dev.id(), 5, LogKind::Snap);
        assert_eq!(decode(&key, &layout, &folder, &sp, &sb).unwrap(), snap);
        assert_ne!(chain_hash(&bytes), chain_hash(&sb));
    }
}
