//! What a user removes from the app (D47): a file from every device, or
//! only this device's copy of it.
//!
//! Removing only this copy is the one place where the engine drops bytes
//! without keeping them in history (rule 2). Another device must say, at
//! that moment, that it holds the same bytes. Two devices that remove the
//! same file at once must not both count on each other, so a device that
//! waits for such an answer says no to the same question about that file,
//! and so does one whose copy is gone. Follow the yes answers from any
//! removed copy: each device gave its yes before it asked for itself, so
//! the chain never comes back to a device already in it, and it ends at
//! one that still has the file.
//!
//! The other device must also know the version this one has, not only hold
//! its bytes. It may have the bytes under an older version (a conflict
//! this device settled a moment ago); its next change would then not
//! replace this device's version, and no one left would settle the two
//! (simulator seed 95, `--remove-ops`, 2026-12-28).

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use syncmax_fs::{Fs, TMP_DIR};
use syncmax_index::{FileRow, Presence};
use syncmax_types::{DeviceId, Entry, Mtime, VersionVector, marked_dir};

use crate::wire::{
    AskHeld, BadMessage, Frame, Held, HeldFile, Kind, hash32, vv_from_wire, vv_to_wire,
};
use crate::{Direction, Engine, Error, Result, ScanReport};

/// Files asked about in one frame.
const ASK_BATCH: usize = 500;

const NOT_HELD: &str = "no connected device has this version of it";

/// Files the user removed from this device only, waiting for another
/// device to say it holds them. At most one at a time.
pub(crate) struct Removal {
    id: u64,
    waiting: BTreeMap<String, Waiting>,
    /// Questions not sent yet.
    unsent: Vec<(DeviceId, Frame)>,
    removed: Vec<String>,
    refused: Vec<(String, String)>,
}

impl Removal {
    /// `path` stays. The user asked about files: a folder's entry (D57)
    /// is not one, and is not told of.
    fn refuse(&mut self, path: String, why: String) {
        if marked_dir(&path).is_none() {
            self.refused.push((path, why));
        }
    }
}

struct Waiting {
    list_hash: [u8; 32],
    version: VersionVector,
    /// Devices asked that have not answered.
    asked: BTreeSet<DeviceId>,
}

/// How far a removal from this device is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemovalStatus {
    pub id: u64,
    /// Files and folders no device has answered for yet. Zero: it is done.
    pub waiting: usize,
    pub removed: Vec<String>,
    /// Files that stayed here, each with why.
    pub refused: Vec<(String, String)>,
}

/// The order in which things leave the disk: files first, then folders,
/// each after the ones in it.
pub(crate) fn leave_first<T>(items: &mut [T], path: impl Fn(&T) -> &String) {
    items.sort_by(|a, b| {
        let (a, b) = (path(a), path(b));
        match (marked_dir(a), marked_dir(b)) {
            (Some(a), Some(b)) => b.cmp(a),
            (a_dir, b_dir) => a_dir.is_some().cmp(&b_dir.is_some()).then(a.cmp(b)),
        }
    });
}

fn refused(why: impl Into<String>) -> Error {
    Error::Refused(why.into())
}

impl<F: Fs> Engine<F> {
    /// Delete files from the folder on every device. `paths` may name
    /// directories: every file in them the index knows goes. This device's
    /// copy goes to history (rule 2), as the other devices' copies do when
    /// the delete reaches them.
    pub fn delete(&mut self, paths: &[String], now: Mtime) -> Result<ScanReport> {
        if self.receiving_only() {
            return Err(refused(
                "This folder is Receive only on this device, so a delete here would not \
                 reach your other devices. Change it in the folder's settings first.",
            ));
        }
        if !self.marker_ok()? {
            return Err(refused("the folder is stopped"));
        }
        let mut rows = self.rows_at(paths)?;
        leave_first(&mut rows, |r| &r.entry.path);
        for row in rows.iter().filter(|r| r.here()) {
            // Keeps the date found, which the check below goes by.
            self.same_on_disk(row)?;
        }
        let all: Vec<&str> = rows.iter().map(|r| r.entry.path.as_str()).collect();
        self.ready_for_user(&all)?;
        let mut gone = Vec::with_capacity(rows.len());
        for row in &rows {
            let path = &row.entry.path;
            let mut e = self.tombstone(&row.entry, now);
            if !row.here() {
                // Other devices keep their copy in their own history.
                self.ix
                    .tx(|_| self.record_local(&mut e, Some(row), None, &[]))?;
                gone.push(e);
                continue;
            }
            if let Some(dir) = marked_dir(path) {
                self.remove_dir(dir)?;
                self.ix
                    .tx(|_| self.record_local(&mut e, Some(row), None, &[]))?;
                gone.push(e);
                continue;
            }
            let chunks = self.ix.file_chunks(row.id)?;
            let stored = self.stash(path, now)?;
            self.prune_dirs(path)?;
            self.ix.tx(|ix| -> Result<()> {
                ix.add_history(&row.entry, &stored, &chunks, now, "deleted")?;
                self.record_local(&mut e, Some(row), None, &[])?;
                Ok(())
            })?;
            gone.push(e);
        }
        Ok(self.local_report(gone))
    }

    /// Remove files, or everything in directories, from this device only.
    /// Asks every connected device whether it holds the same bytes; each
    /// file goes once one says yes. Follow it with [`Engine::removal`].
    pub fn start_removal(&mut self, paths: &[String]) -> Result<u64> {
        if self.direction == Direction::SendOnly {
            return Err(refused(
                "This folder is Send only on this device, so a removed file could not \
                 come back. Change it in the folder's settings first.",
            ));
        }
        if self.removal.as_ref().is_some_and(|r| !r.waiting.is_empty()) {
            return Err(refused("Another removal is still running."));
        }
        if !self.marker_ok()? {
            return Err(refused("the folder is stopped"));
        }
        let askable: BTreeSet<DeviceId> = self
            .peers
            .iter()
            .filter(|(_, p)| p.sent.is_some() && p.answers_held)
            .map(|(d, _)| *d)
            .collect();
        if askable.is_empty() {
            return Err(refused(
                "Connect another device that has these files first, with Syncmax 0.2.17 or \
                 later. A file is removed here only once another device says it has it.",
            ));
        }
        self.removals += 1;
        let mut r = Removal {
            id: self.removals,
            waiting: BTreeMap::new(),
            unsent: Vec::new(),
            removed: Vec::new(),
            refused: Vec::new(),
        };
        for row in self.rows_at(paths)?.into_iter().filter(FileRow::here) {
            let path = row.entry.path.clone();
            if let Some(why) = self.not_removable(&row)? {
                r.refuse(path, why);
                continue;
            }
            let w = Waiting {
                list_hash: row.entry.list_hash,
                version: row.entry.version,
                asked: askable.clone(),
            };
            r.waiting.insert(path, w);
        }
        let mut files: Vec<HeldFile> = r
            .waiting
            .iter()
            .map(|(path, w)| HeldFile {
                path: path.clone(),
                list_hash: w.list_hash.to_vec(),
                version: vv_to_wire(&w.version),
            })
            .collect();
        leave_first(&mut files, |f| &f.path);
        for batch in files.chunks(ASK_BATCH) {
            for peer in &askable {
                let ask = AskHeld {
                    id: r.id,
                    files: batch.to_vec(),
                };
                r.unsent.push((*peer, Frame::new(Kind::AskHeld(ask))));
            }
        }
        let id = r.id;
        self.removal = Some(r);
        Ok(id)
    }

    /// The last removal started, or None if there was none since the
    /// folder opened.
    pub fn removal(&self) -> Option<RemovalStatus> {
        self.removal.as_ref().map(|r| RemovalStatus {
            id: r.id,
            waiting: r.waiting.len(),
            removed: r.removed.clone(),
            refused: r.refused.clone(),
        })
    }

    /// Stop waiting: the files not removed yet stay.
    pub fn cancel_removal(&mut self) {
        if let Some(r) = &mut self.removal {
            r.unsent.clear();
            for (path, _) in std::mem::take(&mut r.waiting) {
                r.refuse(path, "no device answered in time".into());
            }
        }
    }

    /// Fetch files removed from this device again; directories bring back
    /// everything in them. Returns how many files are on their way, or
    /// folders if there is no file.
    pub fn bring_back(&mut self, paths: &[String]) -> Result<usize> {
        if self.direction == Direction::SendOnly {
            return Err(refused(
                "This folder is Send only on this device, so nothing comes in. Change it in \
                 the folder's settings first.",
            ));
        }
        let rows = self.rows_at(paths)?;
        let away: Vec<&FileRow> = rows
            .iter()
            .filter(|r| r.presence == Presence::Removed)
            .collect();
        self.ix.tx(|ix| -> Result<()> {
            for row in &away {
                let path = &row.entry.path;
                ix.set_presence(path, Presence::Wanted)?;
                // A waiting version is newer than the one removed.
                if ix.get_need(path)?.is_none() {
                    let peer = row.source.unwrap_or(self.cfg.device);
                    let list = ix.file_chunks(row.id)?;
                    let id = ix.put_need(&peer, &row.entry, None, Some(&list))?;
                    if self.ignores.is_ignored(path) {
                        ix.hold_ignored_need(id)?;
                    }
                }
            }
            Ok(())
        })?;
        let files = away
            .iter()
            .filter(|r| marked_dir(&r.entry.path).is_none())
            .count();
        Ok(if files == 0 { away.len() } else { files })
    }

    fn rows_at(&self, paths: &[String]) -> Result<Vec<FileRow>> {
        let mut rows = BTreeMap::new();
        for p in paths {
            for row in self.ix.live_at_or_under(p)? {
                rows.insert(row.entry.path.clone(), row);
            }
        }
        if rows.is_empty() {
            return Err(refused("These files are no longer in the folder."));
        }
        Ok(rows.into_values().collect())
    }

    /// Why this device's copy of `row` cannot go now.
    fn not_removable(&self, row: &FileRow) -> Result<Option<String>> {
        let path = &row.entry.path;
        Ok(if row.private {
            Some("it has a change that was not sent to your other devices".into())
        } else if self.ignores.is_ignored(path) {
            Some("it is ignored on this device".into())
        } else if self.fetch.jobs.contains_key(path) || self.ix.get_need(path)?.is_some() {
            Some("a newer version of it is still syncing".into())
        } else if !self.same_on_disk(row)? {
            Some("it changed just now".into())
        } else {
            None
        })
    }

    pub(crate) fn unsent_asks(&mut self, out: &mut Vec<(DeviceId, Frame)>) {
        let Some(r) = &mut self.removal else { return };
        for (peer, frame) in r.unsent.drain(..) {
            let (Some(p), Some(Kind::AskHeld(ask))) = (self.peers.get_mut(&peer), &frame.kind)
            else {
                continue;
            };
            let paths = ask.files.iter().map(|f| f.path.clone()).collect();
            p.asked_held.push_back(paths);
            out.push((peer, frame));
        }
    }

    /// Another device wants to drop its copy: does this one hold the same
    /// bytes, and mean to keep them?
    pub(crate) fn answer_held(&mut self, ask: AskHeld) -> Result<Vec<Frame>> {
        let ok = self.marker_ok()?;
        let mut held = Vec::with_capacity(ask.files.len());
        for f in &ask.files {
            let hash = hash32(&f.list_hash, "list hash")?;
            let version = vv_from_wire(&f.version)?;
            held.push(ok && self.holds(&f.path, &hash, &version)?);
        }
        Ok(vec![Frame::new(Kind::Held(Held { id: ask.id, held }))])
    }

    fn holds(&self, path: &str, list_hash: &[u8; 32], v: &VersionVector) -> Result<bool> {
        let leaving = |r: &Removal| r.waiting.contains_key(path);
        if self.removal.as_ref().is_some_and(leaving) || self.ignores.is_ignored(path) {
            return Ok(false);
        }
        let Some(row) = self.ix.get_file(path)? else {
            return Ok(false);
        };
        Ok(row.here()
            && !row.private
            && row.entry.list_hash == *list_hash
            && row.entry.version.dominates_or_equals(v)
            && self.same_on_disk(&row)?)
    }

    pub(crate) fn on_held(&mut self, peer: DeviceId, a: Held) -> Result<()> {
        // Answers come back in the order of the questions, and each covers
        // the files of one question, in their order.
        let Some(files) = self
            .peers
            .get_mut(&peer)
            .and_then(|p| p.asked_held.pop_front())
        else {
            return Err(BadMessage("an answer to no question".into()).into());
        };
        if files.len() != a.held.len() {
            return Err(BadMessage("an answer for another number of files".into()).into());
        }
        let Some(r) = self.removal.as_mut().filter(|r| r.id == a.id) else {
            return Ok(());
        };
        let mut go = Vec::new();
        for (path, held) in files.into_iter().zip(a.held) {
            let Some(w) = r.waiting.get_mut(&path) else {
                continue;
            };
            if held {
                go.push((path, w.version.clone()));
            } else {
                w.asked.remove(&peer);
            }
        }
        self.drop_copies(go)?;
        self.refuse_unanswered();
        Ok(())
    }

    /// A device that went away answers nothing.
    pub(crate) fn no_answer_from(&mut self, peer: &DeviceId) {
        if let Some(r) = &mut self.removal {
            r.unsent.retain(|(d, _)| d != peer);
            for w in r.waiting.values_mut() {
                w.asked.remove(peer);
            }
        }
        self.refuse_unanswered();
    }

    fn refuse_unanswered(&mut self) {
        let Some(r) = &mut self.removal else { return };
        let none: Vec<String> = r
            .waiting
            .iter()
            .filter(|(_, w)| w.asked.is_empty())
            .map(|(p, _)| p.clone())
            .collect();
        for path in none {
            r.waiting.remove(&path);
            r.refuse(path, NOT_HELD.into());
        }
    }

    /// Remove this device's copy of files another device just said it has.
    fn drop_copies(&mut self, files: Vec<(String, VersionVector)>) -> Result<()> {
        let ok = self.marker_ok()?;
        let mut go = Vec::new();
        for (path, version) in files {
            let why = match self.ix.get_file(&path)? {
                _ if !ok => Some("the folder is stopped".into()),
                Some(row) if row.here() && row.entry.version == version => {
                    self.not_removable(&row)?
                }
                _ => Some("it changed just now".into()),
            };
            match why {
                Some(why) => self.settle(path, Err(why)),
                None => go.push(path),
            }
        }
        if go.is_empty() {
            return Ok(());
        }
        // Marked first, and on disk: if a crash or a power cut loses the
        // move, the file is still there and the next scan clears the mark.
        // The other way round, the scan would take it for a delete.
        self.ix.tx_durable(|ix| -> Result<()> {
            for path in &go {
                ix.set_presence(path, Presence::Removed)?;
            }
            Ok(())
        })?;
        leave_first(&mut go, |p| p);
        for path in go {
            if let Some(dir) = marked_dir(&path) {
                self.remove_dir(dir)?;
                if self.fs.is_dir(dir)? {
                    // A file in it stays, so it does.
                    self.ix.set_presence(&path, Presence::Here)?;
                }
                self.settle(path, Ok(()));
                continue;
            }
            // Two steps, so a crash leaves the file or a temp file, never
            // half of either.
            let result = match self.move_to_temp(&path) {
                Ok(temp) => {
                    if let Err(e) = self.fs.remove_owned(&temp) {
                        // Left for the start-up clean-up of .syncmax/tmp.
                        syncmax_types::log!("could not remove a temp file", "{temp}: {e}");
                    }
                    Ok(())
                }
                // Still at its path, for example open in another program.
                // If even the mark cannot be cleared, the next scan does it.
                Err(e) => {
                    syncmax_types::log!("could not remove a file from here", "{path}: {e}");
                    if matches!(self.fs.stat(&path), Ok(Some(_))) {
                        self.ix.set_presence(&path, Presence::Here)?;
                    }
                    Err(format!("it could not be removed: {e}"))
                }
            };
            self.settle(path.clone(), result);
            self.prune_dirs(&path)?;
        }
        Ok(())
    }

    fn settle(&mut self, path: String, result: std::result::Result<(), String>) {
        let Some(r) = &mut self.removal else { return };
        r.waiting.remove(&path);
        match result {
            Ok(()) if marked_dir(&path).is_none() => r.removed.push(path),
            Ok(()) => {}
            Err(why) => r.refuse(path, why),
        }
    }

    pub(crate) fn move_to_temp(&self, path: &str) -> io::Result<String> {
        for n in 0.. {
            let to = format!("{TMP_DIR}/removed-{n}.tmp");
            match self.fs.rename_noreplace(path, &to) {
                Ok(()) => return Ok(to),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        unreachable!("temp names run out")
    }

    /// A version from another device for a file whose bytes are not here.
    /// None: hold it. Two versions made apart are for the devices that
    /// have the bytes to settle; what they agree on arrives after. That
    /// goes for equal bytes too: a version merged here would be announced
    /// to no one, as the bytes are not here.
    pub(crate) fn plan_absent(
        &self,
        row: &FileRow,
        remote: &Entry,
    ) -> Result<Option<crate::decide::Action>> {
        use crate::decide::Action;
        use syncmax_types::Order;
        let wanted = row.presence == Presence::Wanted;
        let place = |entry: Entry| Action::Write { entry, copy: None };
        let order = remote.version.compare(&row.entry.version);
        Ok(match order {
            Order::Less => Some(Action::Ignore),
            Order::Equal if !wanted => Some(Action::Ignore),
            Order::Equal => Some(place(remote.clone())),
            Order::Greater if remote.deleted => Some(Action::Meta(remote.clone())),
            Order::Greater if wanted => Some(place(remote.clone())),
            Order::Greater => Some(Action::Note(remote.clone())),
            Order::Concurrent if wanted && remote.same_content(&row.entry) => {
                match self.plan(Some(&row.entry), remote)? {
                    Action::Meta(e) => Some(place(e)),
                    other => Some(other),
                }
            }
            Order::Concurrent => None,
        })
    }
}
