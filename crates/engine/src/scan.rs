//! Scanning: compare the disk with the index and record local changes.

use std::collections::BTreeMap;
use std::io;

use syncmax_chunker::{chunk_stream, list_hash, splice_between};
use syncmax_fs::{FileMeta, Fs};
use syncmax_index::{Delta, FileRow};
use syncmax_types::{ChunkRef, Entry, Mtime};

use crate::{Engine, Result, ScanReport};

/// Files recorded per index transaction, so a huge first scan does not hold
/// every chunk list in memory at once.
const BATCH: usize = 256;

pub(crate) fn empty_list_hash() -> [u8; 32] {
    list_hash(std::iter::empty())
}

impl<F: Fs> Engine<F> {
    /// Look for local changes and record each as a new version.
    pub fn scan(&mut self, now: Mtime) -> Result<ScanReport> {
        if !self.marker_ok()? {
            return Ok(ScanReport {
                changed: Vec::new(),
                stopped: true,
            });
        }
        self.rescan = false;
        let mut disk: BTreeMap<String, FileMeta> = BTreeMap::new();
        self.fs.walk(&mut |m| {
            disk.insert(m.path.clone(), m);
        })?;
        let mut changed: Vec<(FileMeta, Option<FileRow>)> = Vec::new();
        let mut gone: Vec<FileRow> = Vec::new();
        self.ix
            .for_each_file(|row| match disk.remove(&row.entry.path) {
                Some(m) => {
                    if row.entry.deleted || m.size != row.entry.size || m.mtime != row.entry.mtime {
                        changed.push((m, Some(row)));
                    }
                }
                None if !row.entry.deleted => gone.push(row),
                None => {}
            })?;
        changed.extend(disk.into_values().map(|m| (m, None)));

        let mut report = ScanReport::default();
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
                        ix.set_file_mtime(&p.entry.path, meta.mtime)?;
                        continue;
                    }
                    let delta = match live {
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
                        // Same bytes elsewhere (a rename or copy): a peer can
                        // build the list from its own copy.
                        None => ix.list_by_hash(&hash)?.map(|_| Delta {
                            base_path: meta.path.clone(),
                            base_hash: hash,
                            start: 0,
                            removed: 0,
                            added: 0,
                        }),
                    };
                    let e = Entry {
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
                    ix.put_file(&e, None, delta.as_ref(), list)?;
                    report.changed.push(e);
                }
                Ok(())
            })?;
        }
        self.ix.tx(|ix| -> Result<()> {
            for row in &gone {
                let e = Entry {
                    size: 0,
                    mtime: now,
                    version: row.entry.version.bumped(self.cfg.device),
                    deleted: true,
                    origin: self.cfg.device,
                    list_hash: empty_list_hash(),
                    chunk_count: 0,
                    path: row.entry.path.clone(),
                };
                ix.put_file(&e, None, None, &[])?;
                report.changed.push(e);
            }
            Ok(())
        })?;
        Ok(report)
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
