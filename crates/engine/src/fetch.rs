//! Assembling files from chunks: local copies first (renames and copies
//! cost nothing), then the peer that announced the version. Every chunk is
//! checked against its keyed hash before it is written anywhere.
//!
//! Memory stays flat in file size: chunk bytes go straight into the temp
//! file at their offset, and only a bounded number of requests are open.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{self, SeekFrom};

use syncmax_fs::{Fs, ReadSeek, TempFile};
use syncmax_types::{ChunkId, ChunkRef, DeviceId, VersionVector};

use crate::decide::Action;
use crate::wire::{ChunkData, Chunks, Frame, GetChunks, Kind, hash32};
use crate::{Engine, Result};

/// Files assembled at once. With 64, a first sync of small files waited a
/// round trip behind a big file's chunks for every 64 files; 256 took
/// scenario 1 from 8.5 s to 6.6 s (one run each, 2026-12-16).
pub(crate) const MAX_JOBS: usize = 256;
/// Chunk bytes requested and not yet received, per engine.
const MAX_OUT: u64 = 16 << 20;
/// Chunks per request.
const PER_REQUEST: usize = 32;

/// The exact version a job or a set-aside is for. A path alone is not
/// enough: a newer need can take the path while an old answer is in flight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Want {
    pub version: VersionVector,
    pub list_hash: [u8; 32],
}

impl Want {
    pub fn of(e: &syncmax_types::Entry) -> Self {
        Self {
            version: e.version.clone(),
            list_hash: e.list_hash,
        }
    }
}

/// A need set aside because peers answered "missing" for its chunks.
pub(crate) struct Stall {
    pub want: Want,
    /// Peers that answered "missing" for this version.
    pub tried: BTreeSet<DeviceId>,
}

pub(crate) struct Job {
    pub need_id: i64,
    pub want: Want,
    pub peer: DeviceId,
    pub action: Action,
    pub list: Vec<ChunkRef>,
    pub temp: String,
    pub file: Box<dyn TempFile>,
    pub missing: usize,
}

#[derive(Default)]
pub(crate) struct Fetch {
    /// By need path.
    pub jobs: BTreeMap<String, Job>,
    /// Chunk id -> (job path, offset) waiting for its bytes.
    waiting: HashMap<ChunkId, Vec<(String, u64)>>,
    /// Ids to request, per peer, with their length.
    queue: BTreeMap<DeviceId, VecDeque<(ChunkId, u32)>>,
    /// Ids queued or requested, so none is asked for twice.
    pending: HashSet<ChunkId>,
    /// Open requests: id -> (peer, chunks with lengths).
    requests: BTreeMap<u64, (DeviceId, Vec<(ChunkId, u32)>)>,
    bytes_out: u64,
    next_req: u64,
    /// Needs whose chunks a peer reported missing, by path. The executor
    /// retries each from a connected peer not yet tried; when none is left,
    /// it waits for the next index batch, which clears the set.
    pub stalled: BTreeMap<String, Stall>,
    /// Needs whose device is away and whose bytes are not all here, by
    /// path. Looking again means reading files and writing a temp file, so
    /// it waits for a connected device or a change of the local files.
    tried_alone: BTreeMap<String, Want>,
    /// The local sequence `tried_alone` is true for.
    tried_at: u64,
}

impl Fetch {
    /// How much of the file at `path` is here, in percent; None while it
    /// is not being fetched.
    pub fn percent(&self, path: &str) -> Option<u8> {
        let job = self.jobs.get(path)?;
        let all = job.list.len().max(1);
        Some((all.saturating_sub(job.missing) * 100 / all) as u8)
    }

    /// One line on what is in flight, for diagnostics.
    pub fn describe(&self) -> String {
        let jobs: Vec<String> = self
            .jobs
            .iter()
            .map(|(p, j)| format!("{p} missing={} peer={}", j.missing, j.peer.short()))
            .collect();
        format!(
            "jobs [{}], waiting {}, pending {}, queued {}, requests {}, bytes_out {}, stalled {:?}",
            jobs.join(", "),
            self.waiting.len(),
            self.pending.len(),
            self.queue.values().map(|q| q.len()).sum::<usize>(),
            self.requests.len(),
            self.bytes_out,
            self.stalled.keys().collect::<Vec<_>>()
        )
    }

    pub fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Record that `peer` lacks chunks of `want` at `path`.
    fn set_aside(&mut self, path: String, want: Want, peer: DeviceId) {
        let stall = self.stalled.entry(path).or_insert_with(|| Stall {
            want: want.clone(),
            tried: BTreeSet::new(),
        });
        if stall.want != want {
            *stall = Stall {
                want,
                tried: BTreeSet::new(),
            };
        }
        stall.tried.insert(peer);
    }

    /// Files changed here since the last call: bytes that were missing may
    /// be on this device now.
    pub fn local_changed(&mut self, local_seq: u64) {
        if self.tried_at != local_seq {
            self.tried_at = local_seq;
            self.tried_alone.clear();
        }
    }

    pub fn tried_alone(&self, path: &str, want: &Want) -> bool {
        self.tried_alone.get(path) == Some(want)
    }

    pub fn set_tried_alone(&mut self, path: String, want: Want) {
        self.tried_alone.insert(path, want);
    }

    /// Forget everything in flight with `peer` (it disconnected).
    pub fn drop_peer(&mut self, peer: &DeviceId) -> Vec<Job> {
        for (id, _) in self.queue.remove(peer).unwrap_or_default() {
            self.pending.remove(&id);
        }
        let gone: Vec<u64> = self
            .requests
            .iter()
            .filter(|(_, (p, _))| p == peer)
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            let (_, ids) = self.requests.remove(&id).expect("request");
            for (c, len) in ids {
                self.pending.remove(&c);
                self.bytes_out -= u64::from(len);
            }
        }
        let paths: Vec<String> = self
            .jobs
            .iter()
            .filter(|(_, j)| j.peer == *peer)
            .map(|(p, _)| p.clone())
            .collect();
        paths.iter().filter_map(|p| self.take_job(p)).collect()
    }

    /// Wait for a job's missing chunks and queue the ones not asked for yet.
    /// A file that fits in one request goes to the front of the queue: in
    /// a first sync, small files queued behind a 64 MiB file left the
    /// receiver idle for 1.4 s (profile, 2026-12-16). Most small files are
    /// one chunk, so a big file still gets most of the `MAX_OUT` budget
    /// meanwhile. Many files of nearly a full request each would hold a
    /// big file back until they are done; that delays it but never stops it.
    fn enqueue(&mut self, path: &str, peer: DeviceId, wants: &[(ChunkRef, u64)]) {
        let small = wants.len() <= PER_REQUEST;
        for (c, off) in wants {
            self.waiting
                .entry(c.id)
                .or_default()
                .push((path.to_string(), *off));
            if self.pending.insert(c.id) {
                let q = self.queue.entry(peer).or_default();
                if small {
                    q.push_front((c.id, c.len));
                } else {
                    q.push_back((c.id, c.len));
                }
            }
        }
    }

    /// Remove a job and every wait on it. Its temp file is the caller's to delete.
    pub fn take_job(&mut self, path: &str) -> Option<Job> {
        let job = self.jobs.remove(path)?;
        for c in &job.list {
            if let Some(w) = self.waiting.get_mut(&c.id) {
                w.retain(|(p, _)| p != path);
                if w.is_empty() {
                    self.waiting.remove(&c.id);
                }
            }
        }
        Some(job)
    }

    /// GetChunks frames for queued ids, to peers that are online, while the
    /// bytes in flight stay under the limit.
    /// Queue every awaited chunk that has no live request, to the peer of
    /// a job that waits for it. The pending set is rebuilt from the queue
    /// and the open requests first, so no error path can leave an id marked
    /// pending with nothing behind it (simulator seeds 144 and 228).
    fn rearm(&mut self) {
        self.pending = self
            .queue
            .values()
            .flatten()
            .map(|(id, _)| *id)
            .chain(
                self.requests
                    .values()
                    .flat_map(|(_, v)| v.iter().map(|(id, _)| *id)),
            )
            .collect();
        let lost: Vec<ChunkId> = self
            .waiting
            .keys()
            .filter(|id| !self.pending.contains(id))
            .copied()
            .collect();
        for id in lost {
            let job = self.waiting[&id].iter().find_map(|(p, _)| self.jobs.get(p));
            let Some(job) = job else { continue };
            let len = job.list.iter().find(|c| c.id == id).map_or(0, |c| c.len);
            let peer = job.peer;
            self.pending.insert(id);
            self.queue.entry(peer).or_default().push_back((id, len));
        }
    }

    pub fn requests(&mut self, online: &BTreeSet<DeviceId>) -> Vec<(DeviceId, Frame)> {
        // Undo may try a locally authored base before any peer is
        // online. Its aborted job must not reserve those chunks forever.
        self.queue.retain(|peer, _| online.contains(peer));
        self.rearm();
        let mut out = Vec::new();
        let peers: Vec<DeviceId> = self
            .queue
            .keys()
            .filter(|p| online.contains(p))
            .copied()
            .collect();
        for peer in peers {
            while self.bytes_out < MAX_OUT {
                let q = self.queue.get_mut(&peer).expect("queue");
                let mut batch = Vec::new();
                while batch.len() < PER_REQUEST {
                    let Some((id, len)) = q.pop_front() else {
                        break;
                    };
                    // Skip ids nobody waits for any more (job dropped).
                    if self.waiting.contains_key(&id) {
                        batch.push((id, len));
                    } else {
                        self.pending.remove(&id);
                    }
                }
                if batch.is_empty() {
                    break;
                }
                self.next_req += 1;
                self.bytes_out += batch.iter().map(|(_, l)| u64::from(*l)).sum::<u64>();
                let ids = batch.iter().map(|(id, _)| id.as_bytes().to_vec()).collect();
                out.push((
                    peer,
                    Frame::new(Kind::GetChunks(GetChunks {
                        req: self.next_req,
                        ids,
                    })),
                ));
                self.requests.insert(self.next_req, (peer, batch));
            }
        }
        self.queue.retain(|_, q| !q.is_empty());
        out
    }
}

/// Read and check one chunk at a location; None if it is not there any more.
fn read_chunk(
    r: &mut dyn ReadSeek,
    offset: u64,
    c: &ChunkRef,
    key: &syncmax_chunker::ChunkKey,
) -> io::Result<Option<Vec<u8>>> {
    r.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0; c.len as usize];
    match r.read_exact(&mut buf) {
        Ok(()) if key.verify(&c.id, &buf) => Ok(Some(buf)),
        Ok(()) => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        Err(e) => Err(e),
    }
}

impl<F: Fs> Engine<F> {
    /// A chunk's bytes from any local copy, checked.
    fn local_chunk(
        &self,
        c: &ChunkRef,
        readers: &mut HashMap<String, Box<dyn ReadSeek>>,
    ) -> Result<Option<Vec<u8>>> {
        for loc in self.ix.chunk_locations(&c.id, 4)? {
            if !readers.contains_key(&loc.path) {
                if readers.len() >= 8 {
                    readers.clear();
                }
                match self.fs.open_read(&loc.path) {
                    Ok(r) => {
                        readers.insert(loc.path.clone(), r);
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e.into()),
                }
            }
            let r = readers.get_mut(&loc.path).expect("reader");
            if let Some(data) = read_chunk(r.as_mut(), loc.offset, c, &self.cfg.chunk_key)? {
                return Ok(Some(data));
            }
        }
        Ok(None)
    }

    /// Start assembling the bytes a need's action calls for.
    pub(crate) fn start_job(
        &mut self,
        need_id: i64,
        want: Want,
        path: &str,
        peer: DeviceId,
        action: Action,
    ) -> Result<()> {
        let list = self.ix.need_chunks(need_id)?;
        let (temp, mut file) = self.fs.create_temp()?;
        let mut readers = HashMap::new();
        let mut wants = Vec::new();
        let mut offset = 0u64;
        for c in &list {
            match self.local_chunk(c, &mut readers)? {
                Some(data) => file.write_at(offset, &data)?,
                None => wants.push((*c, offset)),
            }
            offset += u64::from(c.len);
        }
        let f = &mut self.fetch;
        f.enqueue(path, peer, &wants);
        f.jobs.insert(
            path.to_string(),
            Job {
                need_id,
                want,
                peer,
                action,
                list,
                temp,
                file,
                missing: wants.len(),
            },
        );
        Ok(())
    }

    pub(crate) fn serve_chunks(&self, g: GetChunks) -> Result<Vec<Frame>> {
        let mut readers = HashMap::new();
        let mut items = Vec::with_capacity(g.ids.len());
        for raw in &g.ids {
            let id = ChunkId(hash32(raw, "chunk id")?);
            // The length comes from the first location; local_chunk checks it.
            let found = match self.ix.chunk_locations(&id, 1)?.first() {
                Some(loc) => self.local_chunk(&ChunkRef { id, len: loc.len }, &mut readers)?,
                None => None,
            };
            items.push(match found {
                Some(data) => ChunkData {
                    id: raw.clone(),
                    data,
                    missing: false,
                },
                None => ChunkData {
                    id: raw.clone(),
                    data: Vec::new(),
                    missing: true,
                },
            });
        }
        Ok(vec![Frame::new(Kind::Chunks(Chunks { req: g.req, items }))])
    }

    pub(crate) fn on_chunks(&mut self, peer: DeviceId, c: Chunks) -> Result<()> {
        let Some((from, asked)) = self.fetch.requests.remove(&c.req) else {
            return Ok(()); // stale: the request was dropped
        };
        if from != peer {
            return Err(crate::BadMessage("answer to another peer's request".into()).into());
        }
        let lens: HashMap<ChunkId, u32> = asked.iter().copied().collect();
        self.fetch.bytes_out -= lens.values().map(|l| u64::from(*l)).sum::<u64>();
        let mut answered = HashSet::new();
        for item in c.items {
            let id = ChunkId(hash32(&item.id, "chunk id")?);
            let Some(&len) = lens.get(&id) else { continue };
            answered.insert(id);
            self.fetch.pending.remove(&id);
            if item.missing {
                let paths: Vec<String> = self
                    .fetch
                    .waiting
                    .get(&id)
                    .map(|w| w.iter().map(|(p, _)| p.clone()).collect())
                    .unwrap_or_default();
                for p in paths {
                    if let Some(want) = self.abort_job(&p)? {
                        self.fetch.set_aside(p, want, peer);
                    }
                }
                continue;
            }
            if item.data.len() != len as usize || !self.cfg.chunk_key.verify(&id, &item.data) {
                // Corrupt or wrong: ask again.
                self.requeue(peer, id, len);
                continue;
            }
            for (path, off) in self.fetch.waiting.remove(&id).unwrap_or_default() {
                if let Some(job) = self.fetch.jobs.get_mut(&path) {
                    job.file.write_at(off, &item.data)?;
                    job.missing -= 1;
                }
            }
        }
        // Anything asked for and not answered goes back in the queue.
        for (id, len) in asked {
            if !answered.contains(&id) {
                self.fetch.pending.remove(&id);
                self.requeue(peer, id, len);
            }
        }
        Ok(())
    }

    fn requeue(&mut self, peer: DeviceId, id: ChunkId, len: u32) {
        if self.fetch.waiting.contains_key(&id) && self.fetch.pending.insert(id) {
            self.fetch
                .queue
                .entry(peer)
                .or_default()
                .push_front((id, len));
        }
    }

    /// Drop a job and delete its temp file. Returns what the job was for.
    pub(crate) fn abort_job(&mut self, path: &str) -> Result<Option<Want>> {
        let Some(job) = self.fetch.take_job(path) else {
            return Ok(None);
        };
        drop(job.file);
        self.remove_temp(&job.temp)?;
        Ok(Some(job.want))
    }

    pub(crate) fn remove_temp(&self, temp: &str) -> Result<()> {
        match self.fs.remove_owned(temp) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syncmax_types::ChunkId;

    fn chunks(first: u8, n: u8) -> Vec<(ChunkRef, u64)> {
        (0..n)
            .map(|i| {
                let c = ChunkRef {
                    id: ChunkId([first + i; 32]),
                    len: 64 << 10,
                };
                (c, u64::from(i) * (64 << 10))
            })
            .collect()
    }

    /// A small file queued after a big one is asked for first, so a big
    /// transfer does not hold back many small files (first sync, 2026-12-16).
    #[test]
    fn a_small_file_goes_ahead_of_a_big_one() {
        let peer = DeviceId([9; 32]);
        let mut f = Fetch::default();
        f.enqueue("big", peer, &chunks(0, 200));
        f.enqueue("small", peer, &chunks(220, 1));
        let out = f.requests(&BTreeSet::from([peer]));
        let Some(Kind::GetChunks(first)) = &out[0].1.kind else {
            panic!("expected GetChunks, got {:?}", out[0].1);
        };
        assert_eq!(first.ids[0], vec![220; 32]);
    }
}
