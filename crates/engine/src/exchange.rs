//! Index exchange: hellos, index batches, and chunk lists sent as splices
//! against a base the receiver may hold (plan, choice 5).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use syncmax_chunker::{Splice, apply_splice, list_hash};
use syncmax_fs::{Fs, names};
use syncmax_index::{Delta, FileRow, Index};
use syncmax_types::{ChunkRef, DIR_MARK, DeviceId, Entry, marked_dir};

use crate::wire::{
    self, BadMessage, Frame, GetList, Hello, INLINE_LIST_MAX, IndexBatch, Kind, ListPart,
    WireEntry, chunks_from_wire, chunks_to_wire, hash32,
};
use crate::{Engine, Result};

/// Lists this short always travel in full: a splice saves nothing.
const SMALL_LIST: usize = 16;
const BATCH_ENTRIES: usize = 500;
const LIST_PAGE: usize = 4096;

#[derive(Default)]
pub(crate) struct Peer {
    /// Our sequence the peer holds; None until its hello arrives.
    pub sent: Option<u64>,
    /// The peer's index id, from its hello.
    pub index_id: Option<u64>,
    /// GetList requests sent and not yet answered: (path, list hash).
    pub lists_wanted: BTreeSet<(String, [u8; 32])>,
    /// Pages of lists arriving, by path.
    pub pages: BTreeMap<String, Vec<ChunkRef>>,
    /// It answers `AskHeld` (D47).
    pub answers_held: bool,
    /// The files of each `AskHeld` sent to it and not answered, oldest first.
    pub asked_held: VecDeque<Vec<String>>,
}

fn wire_entry(ix: &Index, row: &FileRow) -> Result<WireEntry> {
    let mut w = WireEntry::from_entry(&row.entry);
    if row.entry.deleted {
        return Ok(w);
    }
    let n = row.entry.chunk_count as usize;
    let splice = row.delta.as_ref().filter(|d| {
        n > SMALL_LIST && (d.added as usize) <= INLINE_LIST_MAX && (d.added as usize) < n
    });
    if let Some(d) = splice {
        let list = ix.file_chunks(row.id)?;
        let (start, end) = (d.start as usize, (d.start + d.added) as usize);
        w.base_path = Some(d.base_path.clone());
        w.base_hash = d.base_hash.to_vec();
        w.sp_start = d.start;
        w.sp_removed = d.removed;
        w.chunks = chunks_to_wire(list.get(start..end).unwrap_or_default());
    } else if n <= INLINE_LIST_MAX {
        w.chunks = chunks_to_wire(&ix.file_chunks(row.id)?);
        w.list_inline = true;
    }
    Ok(w)
}

/// The full chunk list for an incoming entry, if it came inline or as a
/// splice against a list held here. None means it must be fetched.
fn resolve_list(
    ix: &Index,
    w: &WireEntry,
    e: &Entry,
) -> Result<(Option<Vec<ChunkRef>>, Option<Delta>)> {
    if e.deleted {
        return Ok((Some(Vec::new()), None));
    }
    if w.list_inline {
        let list = chunks_from_wire(&w.chunks)?;
        if list_hash(&list) != e.list_hash || list.len() != e.chunk_count as usize {
            return Err(BadMessage(format!("list of {} does not match its hash", e.path)).into());
        }
        return Ok((Some(list), None));
    }
    let Some(base_path) = &w.base_path else {
        return Ok((None, None));
    };
    let base_hash = hash32(&w.base_hash, "base hash")?;
    let base = match ix.get_file(base_path)? {
        Some(f) if !f.entry.deleted && f.entry.list_hash == base_hash => {
            Some(ix.file_chunks(f.id)?)
        }
        _ => match ix.list_by_hash(&base_hash)? {
            Some(l) => Some(l),
            None => match ix.get_need(base_path)? {
                Some(n) if n.has_list && n.entry.list_hash == base_hash => {
                    Some(ix.need_chunks(n.id)?)
                }
                _ => None,
            },
        },
    };
    let Some(base) = base else {
        return Ok((None, None));
    };
    let splice = Splice {
        start: w.sp_start,
        removed: w.sp_removed,
        added: chunks_from_wire(&w.chunks)?,
    };
    let Ok(list) = apply_splice(&base, &splice) else {
        return Ok((None, None));
    };
    if list_hash(&list) != e.list_hash {
        return Ok((None, None));
    }
    let delta = Delta {
        base_path: base_path.clone(),
        base_hash,
        start: splice.start,
        removed: splice.removed,
        added: splice.added.len() as u32,
    };
    Ok((Some(list), Some(delta)))
}

impl<F: Fs> Engine<F> {
    pub(crate) fn hello_for(&self, peer: &DeviceId) -> Result<Frame> {
        let (since_index_id, since) = self.ix.peer_progress(peer)?.unwrap_or((0, 0));
        Ok(Frame::new(Kind::Hello(Hello {
            folder: self.cfg.folder.as_bytes().to_vec(),
            protocol: wire::PROTOCOL,
            index_id: self.ix.index_id()?,
            since_index_id,
            since,
            answers_held: true,
        })))
    }

    pub(crate) fn on_hello(&mut self, peer: DeviceId, h: Hello) -> Result<()> {
        if h.folder != self.cfg.folder.as_bytes() {
            return Err(BadMessage("hello for another folder".into()).into());
        }
        if h.protocol != wire::PROTOCOL {
            return Err(BadMessage(format!("protocol {} not supported", h.protocol)).into());
        }
        let since = if h.since_index_id == self.ix.index_id()? {
            h.since
        } else {
            0
        };
        let p = self.peers.entry(peer).or_default();
        p.sent = Some(since);
        p.index_id = Some(h.index_id);
        p.answers_held = h.answers_held;
        Ok(())
    }

    /// Index batches for every peer that is behind.
    pub(crate) fn announce(&mut self, out: &mut Vec<(DeviceId, Frame)>) -> Result<()> {
        let ids: Vec<DeviceId> = self.peers.keys().copied().collect();
        for peer in ids {
            let Some(mut sent) = self.peers[&peer].sent else {
                continue;
            };
            let mut skipped = false;
            loop {
                let rows = self.ix.files_since(sent, BATCH_ENTRIES)?;
                let Some(last) = rows.last() else {
                    // Undo can remove the highest private row entirely.
                    let high = self.ix.local_seq()?;
                    if high > sent {
                        sent = high;
                        skipped = true;
                    }
                    break;
                };
                let upto = last.seq;
                let mut entries = Vec::new();
                // Skip versions that came from this peer: it has them. Also
                // files removed from this device (D47): it cannot serve
                // them. One that comes back gets a new sequence.
                for row in rows.iter().filter(|r| {
                    !r.private && r.source != Some(peer) && (r.entry.deleted || r.here())
                }) {
                    entries.push(wire_entry(&self.ix, row)?);
                }
                skipped = entries.is_empty();
                if !skipped {
                    out.push((peer, Frame::new(Kind::Index(IndexBatch { entries, upto }))));
                }
                sent = upto;
            }
            if skipped {
                // Still say how far this index got, so the peer's progress
                // (and its next hello) moves past the skipped versions. A
                // cloud peer counts it as committed.
                let batch = IndexBatch {
                    entries: Vec::new(),
                    upto: sent,
                };
                out.push((peer, Frame::new(Kind::Index(batch))));
            }
            self.peers.get_mut(&peer).expect("peer").sent = Some(sent);
        }
        Ok(())
    }

    pub(crate) fn on_index(&mut self, peer: DeviceId, b: IndexBatch) -> Result<()> {
        let index_id = self
            .peers
            .get(&peer)
            .and_then(|p| p.index_id)
            .ok_or_else(|| BadMessage("index before hello".into()))?;
        let mut held = Vec::new();
        self.ix.tx(|ix| -> Result<()> {
            for w in &b.entries {
                if let Err(problem) = names::check_safe(&w.path) {
                    held.push((w.path.clone(), problem.to_string()));
                    continue;
                }
                let e = w.to_entry()?;
                if let Some(dir) = marked_dir(&e.path)
                    && !e.deleted
                    && e.size != 0
                {
                    // Written to on a device with an older version (D57).
                    let why = format!("its {DIR_MARK} file is not empty on another device");
                    held.push((dir.to_string(), why));
                    continue;
                }
                if let Some(l) = ix.get_file(&e.path)?
                    && l.entry.version.dominates_or_equals(&e.version)
                {
                    continue;
                }
                if let Some(n) = ix.get_need(&e.path)?
                    && n.entry.version.dominates_or_equals(&e.version)
                {
                    continue;
                }
                let (list, delta) = resolve_list(ix, w, &e)?;
                let id = ix.put_need(&peer, &e, delta.as_ref(), list.as_deref())?;
                // Kept, so the version is here if the path stops being
                // ignored; held, so it is neither fetched nor applied (D28).
                if self.ignores.is_ignored(&e.path) {
                    ix.hold_ignored_need(id)?;
                }
            }
            ix.set_peer_progress(&peer, index_id, b.upto)?;
            Ok(())
        })?;
        for (path, why) in held {
            self.held.insert(path, why);
        }
        // A newer index may explain chunks the peer reported missing.
        self.fetch.stalled.clear();
        Ok(())
    }

    /// GetList for every need whose list has not arrived yet.
    pub(crate) fn request_lists(&mut self, out: &mut Vec<(DeviceId, Frame)>) -> Result<()> {
        if self.direction == crate::Direction::SendOnly {
            return Ok(());
        }
        for n in self.ix.needs_to_apply(usize::MAX >> 1)? {
            if n.has_list {
                continue;
            }
            let Some(p) = self.peers.get_mut(&n.peer) else {
                continue;
            };
            if p.sent.is_none()
                || !p
                    .lists_wanted
                    .insert((n.entry.path.clone(), n.entry.list_hash))
            {
                continue;
            }
            out.push((
                n.peer,
                Frame::new(Kind::GetList(GetList {
                    path: n.entry.path.clone(),
                    list_hash: n.entry.list_hash.to_vec(),
                })),
            ));
        }
        Ok(())
    }

    pub(crate) fn serve_list(&self, g: GetList) -> Result<Vec<Frame>> {
        let hash = hash32(&g.list_hash, "list hash")?;
        let list = match self.ix.get_file(&g.path)? {
            Some(f) if !f.private && !f.entry.deleted && f.entry.list_hash == hash => {
                Some(self.ix.file_chunks(f.id)?)
            }
            _ => self.ix.list_by_hash(&hash)?,
        };
        let page = |chunks: &[ChunkRef], last: bool, missing: bool| {
            Frame::new(Kind::List(ListPart {
                path: g.path.clone(),
                list_hash: g.list_hash.clone(),
                chunks: chunks_to_wire(chunks),
                last,
                missing,
            }))
        };
        let Some(list) = list else {
            return Ok(vec![page(&[], true, true)]);
        };
        if list.is_empty() {
            return Ok(vec![page(&[], true, false)]);
        }
        let pages: Vec<&[ChunkRef]> = list.chunks(LIST_PAGE).collect();
        Ok(pages
            .iter()
            .enumerate()
            .map(|(i, c)| page(c, i + 1 == pages.len(), false))
            .collect())
    }

    pub(crate) fn on_list(&mut self, peer: DeviceId, part: ListPart) -> Result<()> {
        let hash = hash32(&part.list_hash, "list hash")?;
        let p = self.peers.entry(peer).or_default();
        let mut list = p.pages.remove(&part.path).unwrap_or_default();
        list.extend(chunks_from_wire(&part.chunks)?);
        if !part.last {
            p.pages.insert(part.path, list);
            return Ok(());
        }
        p.lists_wanted.remove(&(part.path.clone(), hash));
        let Some(need) = self.ix.get_need(&part.path)? else {
            return Ok(());
        };
        if need.has_list || need.entry.list_hash != hash {
            return Ok(());
        }
        if part.missing {
            // The peer no longer has this version; a newer one will follow.
            self.ix.remove_need(&part.path)?;
        } else if list_hash(&list) == hash && list.len() == need.entry.chunk_count as usize {
            self.ix.set_need_list(need.id, &list)?;
        } else {
            return Err(
                BadMessage(format!("list for {} does not match its hash", part.path)).into(),
            );
        }
        Ok(())
    }
}
