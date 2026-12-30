//! Scanning: compare the disk with the index and record local changes.

use std::collections::{BTreeMap, HashSet};
use std::io;

use syncmax_chunker::{chunk_stream, list_hash, splice_between};
use syncmax_fs::{FileMeta, Fs};
use syncmax_index::{Delta, FileRow, Index, Presence};
use syncmax_types::{ChunkRef, Entry, Mtime};

use crate::{Engine, Result, ScanReport};

/// Files recorded per index transaction, so a huge first scan does not hold
/// every chunk list in memory at once.
pub(crate) const BATCH: usize = 256;

pub(crate) fn empty_list_hash() -> [u8; 32] {
    list_hash(std::iter::empty())
}

/// Add every directory `path` is in to `full`.
fn mark_parents(path: &str, full: &mut HashSet<String>) {
    let mut rel = path;
    while let Some((parent, _)) = rel.rsplit_once('/') {
        if full.contains(parent) {
            return;
        }
        full.insert(parent.to_string());
        rel = parent;
    }
}

/// How a peer can build a new local version's chunk list: a splice against
/// the live version it replaces, or, for bytes held elsewhere already (a
/// rename or copy), the same list found by its hash.
pub(crate) fn local_delta(
    ix: &Index,
    path: &str,
    live: Option<&FileRow>,
    list: &[ChunkRef],
    hash: [u8; 32],
) -> syncmax_index::Result<Option<Delta>> {
    Ok(match live {
        Some(p) => {
            let old = ix.file_chunks(p.id)?;
            let s = splice_between(&old, list);
            Some(Delta {
                base_path: p.entry.path.clone(),
                base_hash: p.entry.list_hash,
                start: s.start,
                removed: s.removed,
                added: s.added.len() as u32,
            })
        }
        None => ix.list_by_hash(&hash)?.map(|_| Delta {
            base_path: path.to_string(),
            base_hash: hash,
            start: 0,
            removed: 0,
            added: 0,
        }),
    })
}

impl<F: Fs> Engine<F> {
    /// Look for local changes and record each as a new version.
    pub fn scan(&mut self, now: Mtime) -> Result<ScanReport> {
        if !self.marker_ok()? {
            return Ok(ScanReport {
                changed: Vec::new(),
                stopped: true,
                kept_here: Vec::new(),
            });
        }
        self.rescan = false;
        let mut disk: BTreeMap<String, FileMeta> = BTreeMap::new();
        let ig = &self.ignores;
        let mut files = 0;
        let mut dirs: Vec<String> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        // Directories with a file somewhere in them, ignored or not.
        let mut full: HashSet<String> = HashSet::new();
        // Ignored paths are not read at all, and a skipped directory
        // counts once, however much it holds (D28).
        self.fs.walk_except(
            &mut |dir| {
                let skip = ig.dir_ignored(dir);
                let list = if skip { &mut skipped } else { &mut dirs };
                list.push(dir.to_string());
                skip
            },
            &mut |m| {
                mark_parents(&m.path, &mut full);
                if ig.is_ignored(&m.path) {
                    files += 1;
                } else {
                    disk.insert(m.path.clone(), m);
                }
            },
        )?;
        self.ignored = skipped.len() as u64 + files;
        for dir in &skipped {
            mark_parents(dir, &mut full);
        }
        dirs.retain(|d| !full.contains(d));
        self.empty_dirs = dirs.into_iter().collect();
        let mut changed: Vec<(FileMeta, Option<FileRow>)> = Vec::new();
        let mut gone: Vec<FileRow> = Vec::new();
        let ig = &self.ignores;
        self.ix
            // An ignored path keeps its row as it was: not changed, not
            // gone. Its last version stays on every device.
            .for_each_file(|row| match disk.remove(&row.entry.path) {
                _ if ig.is_ignored(&row.entry.path) => {}
                Some(m) => {
                    // A file at a path removed from this device (D47) is
                    // read whatever its size and time say.
                    if !row.here() || m.size != row.entry.size || m.mtime != row.entry.mtime {
                        changed.push((m, Some(row)));
                    }
                }
                // Not a file removed from this device only (D47).
                None if row.here() => gone.push(row),
                None => {}
            })?;
        changed.extend(disk.into_values().map(|m| (m, None)));

        let mut entries = Vec::new();
        // New and changed files first, while a renamed file's old path is
        // still live in the index and can serve as the splice base.
        for batch in changed.chunks(BATCH) {
            let mut lists = Vec::with_capacity(batch.len());
            for (meta, prior) in batch {
                match self.chunk_file(&meta.path) {
                    Ok(list) => lists.push((meta, prior, list)),
                    // Removed since the walk: the next scan records it.
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
            }
            self.ix.tx(|ix| -> Result<()> {
                for (meta, prior, list) in &lists {
                    let hash = list_hash(list.iter());
                    let live = prior.as_ref().filter(|p| !p.entry.deleted);
                    if let Some(p) = live.filter(|p| p.entry.list_hash == hash) {
                        if p.here() {
                            ix.set_file_mtime(&p.entry.path, meta.mtime)?;
                        } else {
                            // Its bytes are back. A new sequence, so peers
                            // that were not told of this version hear it.
                            let e = Entry {
                                mtime: meta.mtime,
                                ..p.entry.clone()
                            };
                            ix.put_file(&e, p.source, p.delta.as_ref(), list)?;
                            ix.set_presence(&e.path, Presence::Here)?;
                        }
                        continue;
                    }
                    let delta = local_delta(ix, &meta.path, live, list, hash)?;
                    let mut e = Entry {
                        path: meta.path.clone(),
                        size: meta.size,
                        mtime: meta.mtime,
                        version: prior
                            .as_ref()
                            .map(|p| p.entry.version.clone())
                            .unwrap_or_default()
                            .bumped(self.cfg.device),
                        deleted: false,
                        origin: self.cfg.device,
                        list_hash: hash,
                        chunk_count: list.len() as u32,
                    };
                    self.record_local(&mut e, prior.as_ref(), delta.as_ref(), list)?;
                    ix.set_presence(&e.path, Presence::Here)?;
                    entries.push(e);
                }
                Ok(())
            })?;
        }
        self.ix.tx(|_| -> Result<()> {
            for row in &gone {
                let mut e = self.tombstone(&row.entry, now);
                self.record_local(&mut e, Some(row), None, &[])?;
                entries.push(e);
            }
            Ok(())
        })?;
        Ok(self.local_report(entries))
    }

    /// A local delete of `e`, as the next version after it.
    pub(crate) fn tombstone(&self, e: &Entry, now: Mtime) -> Entry {
        Entry {
            path: e.path.clone(),
            size: 0,
            mtime: now,
            version: e.version.bumped(self.cfg.device),
            deleted: true,
            origin: self.cfg.device,
            list_hash: empty_list_hash(),
            chunk_count: 0,
        }
    }

    /// Whether the file on disk is still the one in `row`. A changed date
    /// alone does not decide: Android cannot set it on a file that came in,
    /// so the index has another one until the next scan. The bytes do, and
    /// the date found is kept.
    pub(crate) fn same_on_disk(&self, row: &FileRow) -> Result<bool> {
        if !row.here() {
            // Nothing there is what the index says.
            return Ok(self.fs.stat(&row.entry.path)?.is_none());
        }
        Ok(self.unchanged_on_disk(row)?.is_some())
    }

    /// [`Engine::same_on_disk`] for a file that is here: what is there, or
    /// None if it is another file or none.
    pub(crate) fn unchanged_on_disk(&self, row: &FileRow) -> Result<Option<FileMeta>> {
        let path = &row.entry.path;
        let Some(meta) = self.fs.stat(path)?.filter(|m| m.size == row.entry.size) else {
            return Ok(None);
        };
        if meta.mtime == row.entry.mtime {
            return Ok(Some(meta));
        }
        let list = self.chunk_file(path)?;
        // Written to while it was read: the scan will sort it out.
        let still = self.fs.stat(path)?;
        let same = list_hash(list.iter()) == row.entry.list_hash
            && still.is_some_and(|m| m.mtime == meta.mtime && m.size == meta.size);
        if same {
            self.ix.set_file_mtime(path, meta.mtime)?;
        }
        Ok(same.then_some(meta))
    }

    fn chunk_file(&self, path: &str) -> io::Result<Vec<ChunkRef>> {
        let mut list = Vec::new();
        chunk_stream(self.fs.open_read(path)?, &self.cfg.chunk_key, |c, _, _| {
            list.push(c);
            Ok(())
        })?;
        Ok(list)
    }
}
