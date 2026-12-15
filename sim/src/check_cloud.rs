//! Invariants of the cloud store, checked on the store's real contents
//! (no fault applied) after every simulator step:
//!
//! - I6 (D18): every chunk that some device's committed log state names
//!   sits in a pack the store holds. GC must never break it.
//! - I7: every device's log is one unbroken chain: no gap, no segment that
//!   fails its checks, no splice that does not fit.
//!
//! This reads the format with its own small decoder instead of the cloud
//! peer's, so a bug in the peer's reading cannot hide a bug in its writing.

use std::collections::{BTreeMap, HashMap, HashSet};

use syncmax_chunker::{Splice, apply_splice, list_hash};
use syncmax_engine::wire::chunks_from_wire;
use syncmax_store::DataKey;
use syncmax_store::format::Segment;
use syncmax_store::layout::{Layout, LogKind};
use syncmax_store::pack::read_index;
use syncmax_store::segment::{chain_hash, decode};
use syncmax_types::{ChunkId, ChunkRef, DeviceId};

use crate::world::World;

/// One device's log objects by number: segments or snapshots.
type Logs = BTreeMap<u64, String>;

#[derive(Default)]
pub struct StoreCheck {
    /// Pack path -> (write version, chunk ids from the pack's own index).
    packs: HashMap<String, (u64, Vec<ChunkId>)>,
    /// Log object path -> (write version, chain hash, decoded).
    logs: HashMap<String, (u64, [u8; 32], Segment)>,
}

type Objects = BTreeMap<String, u64>;

type State = BTreeMap<String, Option<Vec<ChunkRef>>>;

impl StoreCheck {
    pub fn check(&mut self, w: &World) -> Vec<String> {
        let Some(cloud) = w.cloud.as_ref() else {
            return Vec::new();
        };
        let folder = w.devices[0].cfg.folder;
        let layout = Layout::new(&folder);
        let key = DataKey::from_folder(&cloud.folder_key);
        let objects: Objects = cloud.store.versions();
        let mut out = Vec::new();

        self.packs.retain(|p, _| objects.contains_key(p));
        let mut present: HashSet<ChunkId> = HashSet::new();
        for (path, ver) in &objects {
            let Some(id) = layout.parse_pack(path) else {
                continue;
            };
            if self.packs.get(path).is_none_or(|(v, _)| v != ver) {
                let bytes = cloud.store.raw(path).expect("listed object");
                match read_index(&key, &id, &bytes) {
                    Ok(idx) => {
                        let ids = idx
                            .iter()
                            .map(|c| ChunkId(c.id.clone().try_into().expect("32 bytes")))
                            .collect();
                        self.packs.insert(path.clone(), (*ver, ids));
                    }
                    Err(e) => {
                        out.push(format!("I6 pack {path} unreadable: {e}"));
                        continue;
                    }
                }
            }
            present.extend(self.packs[path].1.iter().copied());
        }

        let mut by_dev: BTreeMap<DeviceId, (Logs, Logs)> = BTreeMap::new();
        for path in objects.keys() {
            if let Some((dev, n, kind)) = layout.parse_log(path) {
                let e = by_dev.entry(dev).or_default();
                match kind {
                    LogKind::Seg => e.0.insert(n, path.clone()),
                    LogKind::Snap => e.1.insert(n, path.clone()),
                };
            }
        }
        self.logs.retain(|p, _| objects.contains_key(p));
        for (dev, (segs, snaps)) in &by_dev {
            let state = match self.chain(&key, &layout, &folder, cloud, &objects, segs, snaps) {
                Ok(s) => s,
                Err(e) => {
                    out.push(format!("I7 log of {}: {e}", dev.short()));
                    continue;
                }
            };
            for (path, list) in &state {
                for c in list.iter().flatten() {
                    if !present.contains(&c.id) {
                        out.push(format!(
                            "I6 {} {path}: chunk {} is in no pack",
                            dev.short(),
                            &c.id.to_string()[..12]
                        ));
                    }
                }
            }
        }
        out
    }

    fn open(
        &mut self,
        key: &DataKey,
        layout: &Layout,
        folder: &syncmax_types::FolderId,
        cloud: &crate::cloud::Cloud,
        path: &str,
        ver: u64,
    ) -> Result<([u8; 32], Segment), String> {
        if let Some((v, h, seg)) = self.logs.get(path)
            && *v == ver
        {
            return Ok((*h, seg.clone()));
        }
        let bytes = cloud.store.raw(path).ok_or("listed object gone")?;
        let h = chain_hash(&bytes);
        let seg = decode(key, layout, folder, path, &bytes).map_err(|e| e.to_string())?;
        self.logs.insert(path.to_string(), (ver, h, seg.clone()));
        Ok((h, seg))
    }

    /// The device's committed state: its latest snapshot, then every
    /// segment after it, each naming the one before.
    #[allow(clippy::too_many_arguments)]
    fn chain(
        &mut self,
        key: &DataKey,
        layout: &Layout,
        folder: &syncmax_types::FolderId,
        cloud: &crate::cloud::Cloud,
        objects: &Objects,
        segs: &BTreeMap<u64, String>,
        snaps: &BTreeMap<u64, String>,
    ) -> Result<State, String> {
        // Start from the oldest point the segments still lead on from: an
        // older snapshot (or nothing) the latest snapshot can be checked
        // against, entries and packs; else from the latest snapshot.
        let latest = snaps.keys().next_back().copied();
        let base = latest.and_then(|s| {
            std::iter::once(0)
                .chain(snaps.keys().copied().filter(|&k| k < s))
                .find(|&b| (b + 1..=s).all(|k| segs.contains_key(&k)))
        });
        let start = match base.or(latest) {
            Some(b) if b > 0 => Some(
                self.open(key, layout, folder, cloud, &snaps[&b], objects[&snaps[&b]])?
                    .1,
            ),
            _ => None,
        };
        let mut state = State::new();
        let mut packs: HashSet<Vec<u8>> = HashSet::new();
        let (mut n, mut prev) = (0u64, [0u8; 32]);
        if let Some(seg) = &start {
            apply(&mut state, seg)?;
            packs.extend(seg.packs.iter().map(|p| p.id.clone()));
            n = seg.n;
            prev = seg.prev.clone().try_into().map_err(|_| "snapshot hash")?;
        }
        let check = match (base, latest) {
            (Some(_), Some(s)) => Some((
                s,
                self.open(key, layout, folder, cloud, &snaps[&s], objects[&snaps[&s]])?
                    .1,
            )),
            _ => None,
        };
        while let Some(path) = segs.get(&(n + 1)) {
            let (h, seg) = self.open(key, layout, folder, cloud, path, objects[path])?;
            if seg.prev != prev {
                return Err(format!("segment {} does not follow {n}", n + 1));
            }
            apply(&mut state, &seg)?;
            packs.extend(seg.packs.iter().map(|p| p.id.clone()));
            (n, prev) = (n + 1, h);
            if let Some((s, snap)) = &check
                && n == *s
            {
                packs.retain(|p| {
                    <[u8; 16]>::try_from(p.as_slice())
                        .is_ok_and(|id| objects.contains_key(&layout.pack(&id)))
                });
                check_snapshot(snap, &state, &packs, &prev)?;
            }
        }
        if let Some((m, _)) = segs.range(n + 1..).next() {
            return Err(format!("gap: segment {m} exists but chain ends at {n}"));
        }
        Ok(state)
    }
}

/// A snapshot must hold the state its segments built, stand for the last
/// of them, and keep every pack they recorded that the store still holds
/// (`packs`): another device may rely on one of them (D18 W1), and a pack
/// in no log is garbage (G2). Packs GC deleted may drop out.
fn check_snapshot(
    snap: &Segment,
    state: &State,
    packs: &HashSet<Vec<u8>>,
    hash: &[u8; 32],
) -> Result<(), String> {
    let mut own = State::new();
    apply(&mut own, snap)?;
    if &own != state || snap.prev.as_slice() != hash {
        return Err(format!("snapshot {} differs from its segments", snap.n));
    }
    let kept: HashSet<&Vec<u8>> = snap.packs.iter().map(|p| &p.id).collect();
    if let Some(p) = packs.iter().find(|p| !kept.contains(p)) {
        return Err(format!(
            "snapshot {} drops pack {}",
            snap.n,
            syncmax_store::layout::hex(p)
        ));
    }
    Ok(())
}

fn apply(state: &mut State, seg: &Segment) -> Result<(), String> {
    if seg.snapshot {
        state.clear();
    }
    for w in &seg.entries {
        let list = if w.deleted {
            None
        } else if w.list_inline {
            Some(chunks_from_wire(&w.chunks).map_err(|e| e.0)?)
        } else {
            let base_path = w.base_path.as_ref().ok_or("entry with no list")?;
            let base = state
                .get(base_path)
                .cloned()
                .flatten()
                .filter(|b| list_hash(b).as_slice() == w.base_hash.as_slice())
                .ok_or_else(|| format!("{}: splice base {base_path} not held", w.path))?;
            let s = Splice {
                start: w.sp_start,
                removed: w.sp_removed,
                added: chunks_from_wire(&w.chunks).map_err(|e| e.0)?,
            };
            Some(apply_splice(&base, &s).map_err(|_| format!("{}: splice", w.path))?)
        };
        if let Some(l) = &list
            && list_hash(l).as_slice() != w.list_hash.as_slice()
        {
            return Err(format!("{}: list hash", w.path));
        }
        state.insert(w.path.clone(), list);
    }
    Ok(())
}
