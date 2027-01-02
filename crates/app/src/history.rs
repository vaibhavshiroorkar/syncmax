//! A folder's kept versions and open conflicts, and the user's actions on
//! them (docs/plans/history-and-conflicts.md). Every call runs on the
//! folder's engine: on its own thread while the daemon runs, else opened
//! here.

use std::sync::mpsc;

use syncmax_daemon::engine::{ActivityQuery, ActivityRow, Conflict, Engine, HistorySettings, Keep};
use syncmax_daemon::folder::{Ev, FolderFs};
use syncmax_types::marked_dir;

use crate::{App, Error, Result};

/// One kept version of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionView {
    /// The id to restore it by.
    pub id: i64,
    /// The path it had.
    pub path: String,
    pub size: u64,
    /// When it was last changed, nanoseconds since 1970.
    pub mtime: i64,
    /// When it was kept, nanoseconds since 1970.
    pub kept_at: i64,
    /// Why it was kept: "replaced", "deleted", "conflict resolved", ...
    pub reason: String,
    /// The device that made this version.
    pub device: String,
}

/// One side of a conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideView {
    pub device: String,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictView {
    /// The path both sides were edited at.
    pub path: String,
    /// Where the other side was kept.
    pub copy_path: String,
    pub copy: SideView,
    /// What is at the path now; None if it was deleted since.
    pub current: Option<SideView>,
}

/// One line of a folder's log (D60).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityView {
    /// Negative for a pairing, which is not in the folder's log.
    pub id: i64,
    /// When this device recorded it, milliseconds since 1970.
    pub at_ms: i64,
    /// "added", "changed", "moved", "deleted" or "restored" for a file. For
    /// a device: "paired", "joined" if it paired with another one (D61),
    /// "removed", or "left" if `device` took this one out (D62).
    pub action: String,
    /// Empty for a device.
    pub path: String,
    /// Where a moved file was before; who removed a device.
    pub from: Option<String>,
    /// It is about a folder (D57), not a file.
    pub dir: bool,
    /// The device that did it, or that was paired.
    pub device: String,
    /// This device did it.
    pub here: bool,
}

fn activity_view(r: ActivityRow, e: &Engine<FolderFs>) -> ActivityView {
    let dir = marked_dir(&r.path).map(str::to_string);
    ActivityView {
        id: r.id,
        at_ms: r.at_ms,
        action: r.action,
        dir: dir.is_some(),
        path: dir.unwrap_or(r.path),
        from: r.from_path,
        device: e.device_name(&r.origin),
        here: r.origin == e.config().device,
    }
}

type Answer<T> = syncmax_daemon::engine::Result<T>;
type Call<T> = Box<dyn FnOnce(&mut Engine<FolderFs>) -> Answer<T> + Send>;
type Look<T> = Box<dyn FnOnce(&Engine<FolderFs>) -> Answer<T> + Send>;

impl App {
    /// What happened in the folder, newest first: its files, and the
    /// devices that came (left out of a search).
    pub fn activity(&self, folder: &str, q: ActivityQuery) -> Result<Vec<ActivityView>> {
        let all = q.path.is_none() && q.find.is_none();
        let limit = q.limit as usize;
        let mut rows: Vec<ActivityView> = self.look_engine(
            folder,
            Box::new(move |e| {
                let rows = e.activity(&q)?;
                Ok(rows.into_iter().map(|r| activity_view(r, e)).collect())
            }),
        )?;
        if all {
            rows.extend(self.pairings(folder)?);
            rows.sort_by_key(|r| std::cmp::Reverse(r.at_ms));
            rows.truncate(limit);
        }
        Ok(rows)
    }

    fn pairings(&self, folder: &str) -> Result<Vec<ActivityView>> {
        let cfg = self.home.load()?;
        let me = self.home.key()?.id().to_string();
        let row = |action: &str, at: i64, device: String| ActivityView {
            id: 0,
            at_ms: at / 1_000_000,
            action: action.into(),
            path: String::new(),
            from: None,
            dir: false,
            device,
            here: false,
        };
        let mut rows = Vec::new();
        for p in cfg.peers {
            if let Some(at) = p.paired.get(folder) {
                rows.push(row("paired", *at, p.name));
            } else if let Some(at) = p.joined.get(folder) {
                rows.push(row("joined", *at, p.name));
            }
        }
        for f in cfg.folders.into_iter().filter(|f| f.id == folder) {
            for g in f.removed.into_values() {
                rows.push(ActivityView {
                    here: g.by == me,
                    from: Some(g.by_name),
                    ..row("removed", g.at, g.name)
                });
            }
            rows.extend(f.left.map(|g| row("left", g.at, g.by_name)));
        }
        for (r, n) in rows.iter_mut().zip(1..) {
            r.id = -n;
        }
        Ok(rows)
    }

    /// Change how much history this device keeps for `folder` (D31) and
    /// prune to it now. Returns how many kept versions went.
    pub fn set_history_settings(&self, folder: &str, s: HistorySettings) -> Result<u64> {
        self.with_engine(
            folder,
            Box::new(move |e| {
                e.set_history_settings(s, syncmax_daemon::folder::now())
                    .map(|n| n as u64)
            }),
        )
    }

    /// Remove every kept version of `folder` on this device. The files in
    /// the folder stay. Returns how many versions went.
    pub fn empty_history(&self, folder: &str) -> Result<u64> {
        self.with_engine(folder, Box::new(|e| e.empty_history().map(|n| n as u64)))
    }

    /// The folder's kept versions, newest first.
    pub fn history(&self, folder: &str) -> Result<Vec<VersionView>> {
        self.with_engine(
            folder,
            Box::new(|e| {
                Ok(e.history(None)?
                    .into_iter()
                    .map(|h| VersionView {
                        id: h.id,
                        device: e.device_name(&h.entry.origin),
                        path: h.entry.path,
                        size: h.entry.size,
                        mtime: h.entry.mtime,
                        kept_at: h.stored_at,
                        reason: h.reason,
                    })
                    .collect())
            }),
        )
    }

    /// Put kept version `id` back at its path; a file there goes to
    /// history first. Returns the path.
    pub fn restore(&self, folder: &str, id: i64) -> Result<String> {
        self.with_engine(
            folder,
            Box::new(move |e| {
                let r = e.restore_over(id, syncmax_daemon::folder::now())?;
                Ok(r.changed
                    .iter()
                    .chain(&r.kept_here)
                    .next()
                    .map(|c| c.path.clone())
                    .unwrap_or_default())
            }),
        )
    }

    /// The folder's open conflicts.
    pub fn conflicts(&self, folder: &str) -> Result<Vec<ConflictView>> {
        self.with_engine(
            folder,
            Box::new(|e| {
                let list = e.conflicts()?;
                Ok(list.into_iter().map(|c| conflict_view(e, c)).collect())
            }),
        )
    }

    /// Resolve the conflict whose copy is at `copy_path`.
    pub fn resolve(&self, folder: &str, copy_path: &str, keep: Keep) -> Result<()> {
        let copy_path = copy_path.to_string();
        self.with_engine(
            folder,
            Box::new(move |e| {
                e.resolve(&copy_path, keep, syncmax_daemon::folder::now())?;
                Ok(())
            }),
        )
    }

    /// Run `f` on the engine of folder `folder` (its config id). While the
    /// daemon runs, `f` runs on the folder's thread between polls. Otherwise
    /// the engine is opened here, with the daemon slot held so the daemon
    /// cannot start and open the same folder meanwhile.
    pub(crate) fn with_engine<T: Send + 'static>(&self, folder: &str, f: Call<T>) -> Result<T> {
        self.on_folder(
            folder,
            f,
            |f, e| f(e),
            |f, reply| {
                Ev::Call(Box::new(move |e| {
                    let _ = reply.send(f(e));
                }))
            },
        )
    }

    /// As [`App::with_engine`], for an `f` that only reads: cheap enough to
    /// ask again every second ([`Ev::Look`]).
    pub(crate) fn look_engine<T: Send + 'static>(&self, folder: &str, f: Look<T>) -> Result<T> {
        self.on_folder(
            folder,
            f,
            |f, e| f(e),
            |f, reply| {
                Ev::Look(Box::new(move |e| {
                    let _ = reply.send(f(e));
                }))
            },
        )
    }

    /// Run `f` with `here` on an engine opened here, or with `there` on the
    /// folder's thread.
    fn on_folder<T, F>(
        &self,
        folder: &str,
        f: F,
        here: impl FnOnce(F, &mut Engine<FolderFs>) -> Answer<T>,
        there: impl FnOnce(F, mpsc::Sender<Answer<T>>) -> Ev,
    ) -> Result<T> {
        let slot = self.daemon.lock().expect("daemon lock");
        if slot.is_none() {
            let mut e = syncmax_daemon::open_folder(&self.home, folder, self.opener.clone())?;
            return Ok(here(f, &mut e)?);
        }
        let tx = self
            .calls
            .lock()
            .expect("folder calls lock")
            .get(folder)
            .cloned()
            .ok_or_else(|| Error::State(format!("folder {folder} is not running")))?;
        // Not held while waiting: the UI thread reads the slot (is_running).
        drop(slot);
        let (reply, answer) = mpsc::channel();
        tx.send(there(f, reply))
            .map_err(|_| Error::State("the folder stopped; try again".into()))?;
        let out = answer
            .recv()
            .map_err(|_| Error::State("the folder stopped before answering; try again".into()))?;
        Ok(out?)
    }
}

fn conflict_view(e: &Engine<FolderFs>, c: Conflict) -> ConflictView {
    ConflictView {
        path: c.path,
        copy: SideView {
            device: c.copy_device,
            size: c.copy.size,
            mtime: c.copy.mtime,
        },
        copy_path: c.copy.path,
        current: c.current.map(|cur| SideView {
            device: e.device_name(&cur.origin),
            size: cur.size,
            mtime: cur.mtime,
        }),
    }
}
