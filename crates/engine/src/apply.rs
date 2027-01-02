//! The executor: applies needs by the never-lose-data rules. A user file is
//! only ever moved (into history, to a conflict copy) before a new file is
//! moved into its path; nothing is written in place (rules 1 and 2).

use std::io;

use syncmax_chunker::{ChunkKey, chunk_stream, splice_between};
use syncmax_fs::{Fs, HISTORY_DIR, Placed, Placement, ReadSeek, names};
use syncmax_index::{Delta, FileRow, NeedRow, Presence};
use syncmax_types::{ChunkRef, Entry, Mtime, VersionVector, marked_dir, time::utc_parts};

use crate::decide::{Action, Ctx, decide};
use crate::fetch::{Job, MAX_JOBS, Want};
use crate::{Direction, Engine, Result};

const APPLY_BATCH: usize = 512;

/// What [`Engine::apply`] does about one need. One lives at a time, on the
/// stack, so its size does not matter.
#[allow(clippy::large_enum_variant)]
enum Step {
    /// Nothing can be done now.
    Wait,
    /// The path is ignored here (D28).
    HoldIgnored,
    /// Windows cannot hold a file of this name (rule 7).
    BadName(String),
    /// The sync direction keeps it out (D27).
    Hold,
    /// An empty folder here has the name of this file (D57).
    FolderGivesWay,
    /// This folder's entry has the name of a file (D57).
    EndFolder(Option<FileRow>),
    Act(Action, Option<FileRow>),
    /// Assemble the file, from local copies and from `from` if `online`.
    Fetch {
        action: Action,
        from: syncmax_types::DeviceId,
        online: bool,
    },
}

/// A conflict copy's path, numbered: `dir/x (conflict, ...) 2.txt`. Not as
/// other names are (`syncmax_types::numbered`), since versions before 0.2.26
/// know a conflict copy by this form.
fn numbered_copy(path: &str, n: u32) -> String {
    let (dir, name) = path.rsplit_once('/').map_or(("", path), |(d, n)| (d, n));
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let file = format!("{stem} {n}{ext}");
    if dir.is_empty() {
        file
    } else {
        format!("{dir}/{file}")
    }
}

fn history_name(path: &str, now: Mtime, n: u32) -> String {
    let (y, mo, d, h, mi, s) = utc_parts(now);
    let (dir, name) = path.rsplit_once('/').map_or(("", path), |(d, n)| (d, n));
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let tag = if n == 0 {
        String::new()
    } else {
        format!("-{n}")
    };
    let file = format!("{stem}~{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}{tag}{ext}");
    if dir.is_empty() {
        format!("{HISTORY_DIR}/{file}")
    } else {
        format!("{HISTORY_DIR}/{dir}/{file}")
    }
}

/// True when `r` holds exactly the chunks of `list`, in order.
fn holds_list(r: impl io::Read, key: &ChunkKey, list: &[ChunkRef]) -> io::Result<bool> {
    let mut at = 0;
    let mut ok = true;
    chunk_stream(r, key, |c, _, _| {
        ok &= list.get(at) == Some(&c);
        at += 1;
        Ok(())
    })?;
    Ok(ok && at == list.len())
}

fn delta_from(path: &str, base_hash: [u8; 32], old: &[ChunkRef], new: &[ChunkRef]) -> Delta {
    let s = splice_between(old, new);
    Delta {
        base_path: path.to_string(),
        base_hash,
        start: s.start,
        removed: s.removed,
        added: s.added.len() as u32,
    }
}

impl<F: Fs> Engine<F> {
    pub(crate) fn plan(&self, local: Option<&Entry>, remote: &Entry) -> Result<Action> {
        let ctx = Ctx {
            me: self.cfg.device,
            names: &self.cfg.device_names,
        };
        decide(&ctx, local, remote, |p| {
            Ok(self.ix.get_file(p)?.map(|r| r.entry.version))
        })
    }

    fn plan_need(&self, local: Option<&FileRow>, remote: &Entry) -> Result<Option<Action>> {
        if let Some(row) = local.filter(|r| !r.entry.deleted && !r.here()) {
            return self.plan_absent(row, remote);
        }
        if let Direction::ReceiveOnly { keep_deleted } = self.direction
            && let Some(row) = local
        {
            let mine = &row.entry;
            let order = remote.version.compare(&mine.version);
            // Only Undo queues the base itself. A peer echo cannot undo
            // a local edit because on_index drops equal versions.
            let undo = row.private && order == syncmax_types::Order::Equal;
            if !undo && mine.version.dominates_or_equals(&remote.version) {
                return Ok(Some(Action::Ignore));
            }
            if order == syncmax_types::Order::Concurrent
                || (!undo && keep_deleted && remote.deleted && !mine.deleted)
            {
                return Ok(None);
            }
            if row.private {
                return Ok(Some(if remote.same_content(mine) {
                    Action::Meta(remote.clone())
                } else if remote.deleted {
                    Action::Delete(remote.clone())
                } else {
                    Action::Write {
                        entry: remote.clone(),
                        copy: None,
                    }
                }));
            }
        }
        self.plan(local.map(|r| &r.entry), remote).map(Some)
    }

    /// Apply as many needs as possible now. The daemon calls this 20 times
    /// a second, so with nothing to do it must not touch the disk: the
    /// marker is read just before the first change (rule 6), and work that
    /// cannot go on is not tried again until something changed.
    pub(crate) fn apply(&mut self, now: Mtime) -> Result<()> {
        // Once stopped, a scan or `check_folder` finds the folder again.
        if self.direction == Direction::SendOnly || self.stopped.is_some() || self.guard_blocks()? {
            return Ok(());
        }
        let seq = self.ix.local_seq()?;
        self.fetch.local_changed(seq);
        self.unblock(seq);
        let mut checked = false;
        for need in self.ix.needs_to_apply(APPLY_BATCH)? {
            let step = self.next_step(&need)?;
            if matches!(step, Step::Wait) {
                continue;
            }
            if !checked && !self.marker_ok()? {
                return Ok(());
            }
            checked = true;
            self.take(&need, step, now)?;
        }
        let done: Vec<String> = self
            .fetch
            .jobs
            .iter()
            .filter(|(_, j)| j.missing == 0)
            .map(|(p, _)| p.clone())
            .collect();
        if done.is_empty() || (!checked && !self.marker_ok()?) {
            return Ok(());
        }
        self.complete(done, now)
    }

    /// What to do about a need now, from the index alone.
    fn next_step(&mut self, need: &NeedRow) -> Result<Step> {
        let path = &need.entry.path;
        if self.fetch.jobs.contains_key(path) || self.blocked.contains(path) {
            return Ok(Step::Wait);
        }
        // Every job slot is taken: a need that may start a job waits for
        // a free slot. Deciding the same needs again on every poll cost
        // more than writing the files (first-sync profile, 2026-12-16).
        let folder = marked_dir(path).is_some();
        if self.fetch.jobs.len() >= MAX_JOBS && !need.entry.deleted && !folder {
            return Ok(Step::Wait);
        }
        if self.ignores.is_ignored(path) {
            return Ok(Step::HoldIgnored);
        }
        if !need.entry.deleted
            && self.cfg.windows_names
            && let Some(why) = self.windows_problem(path)?
        {
            return Ok(Step::BadName(why));
        }
        let local = self.ix.get_file(path)?;
        if let Some(dir) = marked_dir(path) {
            let all_gone = need.entry.deleted && local.as_ref().is_none_or(|r| r.entry.deleted);
            if !all_gone && self.no_room(dir)? {
                return Ok(Step::EndFolder(local));
            }
        }
        let Some(action) = self.plan_need(local.as_ref(), &need.entry)? else {
            return Ok(Step::Hold);
        };
        Ok(match action {
            Action::Note(_) if !need.has_list => Step::Wait,
            Action::Ignore | Action::Meta(_) | Action::Note(_) | Action::Delete(_) => {
                Step::Act(action, local)
            }
            Action::Write { .. } if folder => Step::Act(action, local),
            Action::Write { .. } if self.gives_way(path)? => Step::FolderGivesWay,
            Action::Write { .. } | Action::CopyRemote { .. } => {
                let Some(from) = self.fetch_from(need) else {
                    return Ok(Step::Wait);
                };
                let online = self.peers.get(&from).is_some_and(|p| p.sent.is_some());
                let tried = self.fetch.tried_alone(path, &Want::of(&need.entry));
                if !need.has_list || self.fetch.jobs.len() >= MAX_JOBS || (!online && tried) {
                    Step::Wait
                } else {
                    Step::Fetch {
                        action,
                        from,
                        online,
                    }
                }
            }
        })
    }

    fn take(&mut self, need: &NeedRow, step: Step, now: Mtime) -> Result<()> {
        let path = &need.entry.path;
        match step {
            Step::Wait => {}
            Step::HoldIgnored => self.ix.hold_ignored_need(need.id)?,
            Step::BadName(why) => {
                let shown = marked_dir(path).unwrap_or(path);
                self.held.insert(shown.to_string(), why);
                self.ix.remove_need(path)?;
            }
            Step::Hold => self.ix.hold_need(need.id)?,
            Step::FolderGivesWay => self.give_way(path, now)?,
            Step::EndFolder(local) => self.end_dir(need, local.as_ref(), now)?,
            Step::Act(action, local) => match action {
                Action::Ignore => self.ix.remove_need(path)?,
                Action::Meta(e) => self.apply_meta(need, local.as_ref(), &e)?,
                Action::Note(e) => self.note(need, &e)?,
                Action::Delete(e) => self.apply_delete(need, local.as_ref(), &e, now)?,
                Action::Write { entry, .. } if marked_dir(path).is_some() => {
                    self.apply_dir(need, &entry)?;
                }
                other => unreachable!("{other:?} needs a job"),
            },
            Step::Fetch {
                action,
                from,
                online,
            } => {
                let want = Want::of(&need.entry);
                self.start_job(need.id, want.clone(), path, from, action)?;
                if self.fetch.jobs[path].missing > 0 && !online {
                    self.abort_job(path)?;
                    self.fetch.set_tried_alone(path.clone(), want);
                }
            }
        }
        Ok(())
    }

    /// The peer to fetch a need's chunks from: the one that announced it,
    /// or, once peers have answered "missing", a connected peer not yet
    /// asked. Chunks go by id, so any peer that holds them can serve. None
    /// means every connected peer was asked: wait for an index batch.
    fn fetch_from(&mut self, need: &NeedRow) -> Option<syncmax_types::DeviceId> {
        let path = &need.entry.path;
        let Some(stall) = self.fetch.stalled.get(path) else {
            // A saved base may have originated here or its sender may
            // be offline. Any connected peer can serve its chunks by id.
            if !self.peers.get(&need.peer).is_some_and(|p| p.sent.is_some())
                && let Some((id, _)) = self.peers.iter().find(|(_, p)| p.sent.is_some())
            {
                return Some(*id);
            }
            return Some(need.peer);
        };
        if stall.want != Want::of(&need.entry) {
            // Set aside for an older version (simulator seed 16021).
            self.fetch.stalled.remove(path);
            return Some(need.peer);
        }
        self.peers
            .iter()
            .find(|(d, p)| p.sent.is_some() && !stall.tried.contains(d))
            .map(|(d, _)| *d)
    }

    fn windows_problem(&self, path: &str) -> Result<Option<String>> {
        if let Err(p) = names::check_windows(path) {
            return Ok(Some(p.to_string()));
        }
        Ok(self.ix.case_twin(path)?.map(|t| {
            let t = marked_dir(&t).unwrap_or(&t);
            format!("differs only in case from {t}")
        }))
    }

    /// Rule 5: hold back a batch that would replace or delete too much.
    fn guard_blocks(&mut self) -> Result<bool> {
        let n = self.ix.needs_touching_live(self.applies_deletes())?;
        // An approval is used up as its changes are applied. Otherwise one
        // slow download would keep it open for a later mass delete.
        self.guard_approved = self.guard_approved.min(n);
        // Only what came on top is measured, so a small edit during an
        // approved batch does not ask again.
        let new = n - self.guard_approved;
        let big = new > 1000 || (new >= 50 && new * 4 > self.ix.live_file_count()?);
        self.guard_waiting = big.then_some(n);
        Ok(big)
    }

    /// Whether files deleted elsewhere go here too (D27).
    pub(crate) fn applies_deletes(&self) -> bool {
        !matches!(
            self.direction,
            Direction::ReceiveOnly { keep_deleted: true }
        )
    }

    /// True when the disk still holds what the index says is at `path`.
    /// False means a local change the scanner has not seen yet.
    pub(crate) fn disk_matches(&self, path: &str, local: Option<&FileRow>) -> Result<bool> {
        if let Some(dir) = marked_dir(path) {
            // One that is there without an entry is as good as made.
            return Ok(!local.is_some_and(FileRow::here) || self.fs.is_dir(dir)?);
        }
        let disk = self.fs.stat(path)?;
        Ok(match (disk, local.filter(|l| l.here())) {
            (None, None) => true,
            (Some(m), Some(l)) => m.size == l.entry.size && m.mtime == l.entry.mtime,
            _ => false,
        })
    }

    pub(crate) fn source_for(need: &NeedRow, e: &Entry) -> Option<syncmax_types::DeviceId> {
        (e.version == need.entry.version).then_some(need.peer)
    }

    fn apply_meta(&mut self, need: &NeedRow, local: Option<&FileRow>, e: &Entry) -> Result<()> {
        let live = local.filter(|l| !l.entry.deleted && !e.deleted);
        let chunks = match live {
            Some(l) => self.ix.file_chunks(l.id)?,
            None => Vec::new(),
        };
        let delta = live.and_then(|l| l.delta.clone());
        self.ix.tx(|ix| -> Result<()> {
            ix.put_file(e, Self::source_for(need, e), delta.as_ref(), &chunks)?;
            ix.remove_need(&need.entry.path)?;
            Ok(())
        })
    }

    /// A newer version of a file removed from this device (D47): keep what
    /// it is, not its bytes.
    fn note(&mut self, need: &NeedRow, e: &Entry) -> Result<()> {
        let list = self.ix.need_chunks(need.id)?;
        self.ix.tx(|ix| -> Result<()> {
            ix.put_file(e, Some(need.peer), need.delta.as_ref(), &list)?;
            ix.remove_need(&e.path)?;
            Ok(())
        })
    }

    pub(crate) fn apply_delete(
        &mut self,
        need: &NeedRow,
        local: Option<&FileRow>,
        e: &Entry,
        now: Mtime,
    ) -> Result<()> {
        let path = &need.entry.path;
        let local = local.expect("delete needs a local version");
        if !self.disk_matches(path, Some(local))? {
            self.rescan = true;
            return Ok(());
        }
        if let Some(dir) = marked_dir(path) {
            self.remove_dir(dir)?;
            return self.ix.tx(|ix| -> Result<()> {
                ix.put_file(e, Self::source_for(need, e), None, &[])?;
                ix.remove_need(path)?;
                Ok(())
            });
        }
        let chunks = self.ix.file_chunks(local.id)?;
        let stored = self.stash(path, now)?;
        self.prune_dirs(path)?;
        self.ix.tx(|ix| -> Result<()> {
            ix.add_history(&local.entry, &stored, &chunks, now, "deleted")?;
            ix.put_file(e, Self::source_for(need, e), None, &[])?;
            ix.remove_need(path)?;
            Ok(())
        })
    }

    /// Move a user file into history; returns where it went.
    pub(crate) fn stash(&self, path: &str, now: Mtime) -> Result<String> {
        for n in 0.. {
            let to = history_name(path, now, n);
            match self.fs.rename_noreplace(path, &to) {
                Ok(()) => return Ok(to),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        unreachable!("history names run out")
    }

    /// A path for a conflict copy that is free in the index and on disk.
    fn free_copy_path(&self, want: &str) -> Result<String> {
        for n in 1.. {
            let p = if n == 1 {
                want.to_string()
            } else {
                numbered_copy(want, n)
            };
            let taken = self.ix.get_file(&p)?.is_some_and(|r| !r.entry.deleted);
            if !taken && self.fs.stat(&p)?.is_none() {
                return Ok(p);
            }
        }
        unreachable!("copy names run out")
    }

    /// The copy's entry at the path it really got.
    fn copy_at(&self, copy: &Entry, path: String) -> Result<Entry> {
        let version = if path == copy.path {
            copy.version.clone()
        } else {
            self.ix
                .get_file(&path)?
                .map_or_else(VersionVector::new, |r| r.entry.version)
                .bumped(self.cfg.device)
        };
        Ok(Entry {
            path,
            version,
            ..copy.clone()
        })
    }

    /// Re-read the temp file and check it holds exactly the list.
    fn verify_temp(&self, temp: &str, list: &[ChunkRef]) -> Result<bool> {
        Ok(holds_list(
            self.fs.open_read(temp)?,
            &self.cfg.chunk_key,
            list,
        )?)
    }

    /// Jobs that have all their bytes: decide again, then fsync, verify and
    /// move files. New files (nothing live at the path, no conflict copy)
    /// go together through [`Fs::place_temps`], which may place them at
    /// once, and are recorded in one commit. A first sync is almost all
    /// new files, and one at a time it was bound by per-file system calls
    /// (first-sync profile, 2026-12-16). The rest go one at a time.
    fn complete(&mut self, paths: Vec<String>, now: Mtime) -> Result<()> {
        let mut fresh = Vec::new();
        let mut rest = Vec::new();
        for path in paths {
            let Some(job) = self.fetch.take_job(&path) else {
                continue;
            };
            let Some((need, local)) = self.recheck(&path, &job)? else {
                drop(job.file);
                self.remove_temp(&job.temp)?;
                continue;
            };
            let new_file = local.as_ref().is_none_or(|l| !l.here());
            match &job.action {
                Action::Write { entry, copy: None } if new_file => {
                    fresh.push((need, entry.clone(), job));
                }
                _ => rest.push((need, local, job)),
            }
        }
        let placed = self.place_fresh(fresh);
        for (need, local, job) in rest {
            if let Err(e) = self.complete_one(&need, local.as_ref(), job, now) {
                if let Err(p) = placed {
                    syncmax_types::log!("placing new files failed", "{p}");
                }
                return Err(e);
            }
        }
        placed
    }

    /// Is a finished job still wanted as it was decided? Returns the need
    /// and the local row it was decided against; None drops the job.
    fn recheck(&mut self, path: &str, job: &Job) -> Result<Option<(NeedRow, Option<FileRow>)>> {
        let Some(need) = self.ix.get_need(path)?.filter(|n| n.id == job.need_id) else {
            return Ok(None); // a newer version arrived meanwhile
        };
        let local = self.ix.get_file(path)?;
        if self.plan_need(local.as_ref(), &need.entry)?.as_ref() != Some(&job.action) {
            return Ok(None); // the local side changed: decide again
        }
        if !self.disk_matches(path, local.as_ref())? {
            self.rescan = true;
            return Ok(None);
        }
        Ok(Some((need, local)))
    }

    /// Place new files with one call to the file system, then record every
    /// placed one in one index commit. Files placed before an error are
    /// still recorded; the first error is returned after that.
    fn place_fresh(&mut self, fresh: Vec<(NeedRow, Entry, Job)>) -> Result<()> {
        if fresh.is_empty() {
            return Ok(());
        }
        let mut items = Vec::with_capacity(fresh.len());
        let mut lists = Vec::with_capacity(fresh.len());
        let mut rows = Vec::with_capacity(fresh.len());
        for (need, entry, job) in fresh {
            items.push(Placement {
                temp: job.temp.clone(),
                file: job.file,
                to: need.entry.path.clone(),
                mtime: entry.mtime,
            });
            lists.push(job.list);
            rows.push((need, entry, job.temp));
        }
        let key = &self.cfg.chunk_key;
        let check = |i: usize, r: Box<dyn ReadSeek>| holds_list(r, key, &lists[i]);
        let results = self.fs.place_temps(items, &check);
        let mut first_err = None;
        let mut placed = Vec::new();
        for (((need, entry, temp), list), r) in rows.into_iter().zip(lists).zip(results) {
            let path = &need.entry.path;
            let cleanup = match r {
                Ok(Placed::Done) => {
                    placed.push((need, entry, list));
                    continue;
                }
                Ok(Placed::BadData) => {
                    syncmax_types::log!(
                        "an assembled file failed verification; fetching again",
                        "{path}"
                    );
                    self.remove_temp(&temp)
                }
                Ok(Placed::Taken) => self.path_taken(path).and_then(|()| self.remove_temp(&temp)),
                // The temp file is left for the start-up clean-up.
                Err(e) => Err(e.into()),
            };
            match (cleanup, &first_err) {
                (Err(e), None) => first_err = Some(e),
                (Err(e), Some(_)) => syncmax_types::log!("placing a file failed", "{path}: {e}"),
                (Ok(()), _) => {}
            }
        }
        self.ix.tx(|ix| -> Result<()> {
            for (need, entry, list) in &placed {
                ix.put_file(
                    entry,
                    Self::source_for(need, entry),
                    need.delta.as_ref(),
                    list,
                )?;
                ix.set_presence(&entry.path, Presence::Here)?;
                ix.remove_need(&need.entry.path)?;
            }
            Ok(())
        })?;
        first_err.map_or(Ok(()), Err)
    }

    /// One job by the single-file path: fsync, verify, then move files.
    fn complete_one(
        &mut self,
        need: &NeedRow,
        local: Option<&FileRow>,
        mut job: Job,
        now: Mtime,
    ) -> Result<()> {
        job.file.sync()?;
        drop(job.file);
        let temp = job.temp;
        if !self.verify_temp(&temp, &job.list)? {
            let path = &need.entry.path;
            syncmax_types::log!(
                "an assembled file failed verification; fetching again",
                "{path}"
            );
            return self.remove_temp(&temp);
        }
        match job.action {
            Action::Write { entry, copy } => {
                self.finish_write(need, local, &temp, &job.list, &entry, copy, now)
            }
            Action::CopyRemote { copy, keep } => {
                self.finish_copy(need, local, &temp, &job.list, &copy, &keep)
            }
            other => unreachable!("job for {other:?}"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_write(
        &mut self,
        need: &NeedRow,
        local: Option<&FileRow>,
        temp: &str,
        list: &[ChunkRef],
        entry: &Entry,
        copy: Option<Entry>,
        now: Mtime,
    ) -> Result<()> {
        let path = need.entry.path.as_str();
        let live = local.filter(|l| !l.entry.deleted);
        let old = match live {
            Some(l) => self.ix.file_chunks(l.id)?,
            None => Vec::new(),
        };
        let mut copy_row = None;
        let mut stashed = None;
        if let Some(copy) = copy {
            let same = self.ix.get_file(&copy.path)?;
            if same.is_some_and(|r| !r.entry.deleted && r.entry.list_hash == copy.list_hash) {
                // The copy already exists (another device made it first).
                stashed = Some((self.stash(path, now)?, "conflict duplicate"));
            } else {
                let at = self.free_copy_path(&copy.path)?;
                self.fs.rename_noreplace(path, &at)?;
                copy_row = Some(self.copy_at(&copy, at)?);
            }
        } else if live.is_some() {
            stashed = Some((self.stash(path, now)?, "replaced"));
        }
        let placed = match self.fs.rename_noreplace(temp, path) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
            Err(e) => return Err(e.into()),
        };
        if placed {
            self.fs.set_mtime(path, entry.mtime)?;
        } else {
            self.remove_temp(temp)?;
            self.path_taken(path)?;
        }
        let delta = match live {
            Some(l) if l.private => None,
            Some(l) => Some(delta_from(path, l.entry.list_hash, &old, list)),
            None => need.delta.clone(),
        };
        self.ix.tx(|ix| -> Result<()> {
            if let (Some(c), Some(l)) = (&copy_row, live) {
                let d = delta_from(path, l.entry.list_hash, &old, &old);
                ix.put_file(c, None, Some(&d), &old)?;
                ix.set_presence(&c.path, Presence::Here)?;
            }
            if let (Some((stored, why)), Some(l)) = (&stashed, live) {
                ix.add_history(&l.entry, stored, &old, now, why)?;
            }
            if placed {
                ix.put_file(entry, Self::source_for(need, entry), delta.as_ref(), list)?;
                ix.remove_need(path)?;
            }
            Ok(())
        })
    }

    fn finish_copy(
        &mut self,
        need: &NeedRow,
        local: Option<&FileRow>,
        temp: &str,
        list: &[ChunkRef],
        copy: &Entry,
        keep: &Entry,
    ) -> Result<()> {
        let path = need.entry.path.as_str();
        let local = local.expect("the local version won, so it exists");
        let mine = self.ix.file_chunks(local.id)?;
        let existing = self.ix.get_file(&copy.path)?;
        let copy_row =
            if existing.is_some_and(|r| !r.entry.deleted && r.entry.list_hash == copy.list_hash) {
                // The copy already exists. A new version of it here would be
                // one that no device has, if it was removed from this one.
                self.remove_temp(temp)?;
                None
            } else {
                let at = self.free_copy_path(&copy.path)?;
                self.fs.rename_noreplace(temp, &at)?;
                self.fs.set_mtime(&at, copy.mtime)?;
                Some(self.copy_at(copy, at)?)
            };
        let theirs = need.entry.list_hash;
        self.ix.tx(|ix| -> Result<()> {
            if let Some(copy) = &copy_row {
                let same = delta_from(path, theirs, list, list);
                ix.put_file(copy, None, Some(&same), list)?;
            }
            ix.put_file(
                keep,
                None,
                Some(&delta_from(path, theirs, list, &mine)),
                &mine,
            )?;
            ix.remove_need(path)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_for_history_and_numbered_copies() {
        let t = 1_797_244_325_000_000_000;
        assert_eq!(
            history_name("d/x.txt", t, 0),
            ".syncmax/history/d/x~20261214-103205.txt"
        );
        assert_eq!(
            history_name("x", t, 2),
            ".syncmax/history/x~20261214-103205-2"
        );
        assert_eq!(
            numbered_copy("d/x (conflict, a, b).txt", 2),
            "d/x (conflict, a, b) 2.txt"
        );
    }
}
