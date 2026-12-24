//! News worth a notification (G5): what changed in the folders since the
//! user was last told. Decided here, not in the UI, because a phone's
//! background job has no UI. `<home>/notices.json` keeps what was told, so
//! a restart or the next job does not tell it again.

use std::collections::BTreeMap;
use std::fs;

use serde::{Deserialize, Serialize};
use syncmax_daemon::config::write_atomic;
use syncmax_daemon::status::{self, FolderStatus};

use crate::run::SETTLED_FOR;
use crate::{App, AppSettings, Error, Result};

pub(crate) const NOTICES_FILE: &str = "notices.json";

/// At most one conflict notice per folder in this time: a big sync can
/// find conflicts one after the other.
const CONFLICT_EVERY_NS: i64 = 10 * 60 * 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Conflict,
    /// The folder or its marker is gone, so it stopped.
    Stopped,
    /// The mass-change guard waits for the user.
    Approval,
    FirstSync,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    /// A later notice with the same tag replaces this one on screen.
    pub tag: String,
    pub title: String,
    pub text: String,
}

/// What the user was told, by folder id.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Told {
    folders: BTreeMap<String, Seen>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    /// The folder was here before notices were: take its first status as
    /// known, and tell only what changes after it.
    known: bool,
    conflicts: u64,
    conflict_at: i64,
    stopped: bool,
    approval: bool,
    synced: bool,
}

impl App {
    /// The news since the last call, of the kinds Settings has on. News
    /// counts as told once returned, also of a kind that is off: turning
    /// it on later brings no old news.
    pub fn new_notices(&self) -> Result<Vec<Notice>> {
        let mut slot = self.told.lock().expect("notices lock");
        let cfg = self.home.load()?;
        let ids: Vec<&str> = cfg.folders.iter().map(|f| f.id.as_str()).collect();
        let before = match slot.as_ref() {
            Some(t) => Some(t.clone()),
            None => self.read_told()?,
        };
        let mut told = before.clone().unwrap_or_else(|| Told::starting(&ids));
        told.folders.retain(|id, _| ids.contains(&id.as_str()));
        let mut out = Vec::new();
        for s in status::read_all(&self.home.status_dir())? {
            let Some(f) = cfg.folders.iter().find(|f| f.id == s.folder) else {
                continue;
            };
            let seen = told.folders.entry(f.id.clone()).or_default();
            out.extend(seen.news(&f.name, &s));
        }
        if before.as_ref() != Some(&told) {
            let text = serde_json::to_string_pretty(&told).expect("notices serialize");
            write_atomic(&self.home.0.join(NOTICES_FILE), text.as_bytes())?;
        }
        *slot = Some(told);
        if !out.is_empty() {
            let settings = self.app_settings()?;
            out.retain(|n| settings.notifies(n.kind));
        }
        Ok(out)
    }

    fn read_told(&self) -> Result<Option<Told>> {
        let p = self.home.0.join(NOTICES_FILE);
        match fs::read_to_string(&p) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(t) => Ok(Some(t)),
                Err(e) => {
                    // Only a memory: start it over rather than fail.
                    syncmax_types::log!(
                        "the notices memory was unreadable; starting it over",
                        "{e}"
                    );
                    Ok(None)
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::State(format!("{}: {e}", p.display()))),
        }
    }
}

impl AppSettings {
    fn notifies(&self, k: NoticeKind) -> bool {
        match k {
            NoticeKind::Conflict => self.notify_conflicts,
            NoticeKind::Stopped => self.notify_stopped,
            NoticeKind::Approval => self.notify_approval,
            NoticeKind::FirstSync => self.notify_first_sync,
        }
    }
}

impl Told {
    /// No memory yet: the folders already here are known.
    fn starting(ids: &[&str]) -> Self {
        let known = Seen {
            known: true,
            ..Seen::default()
        };
        Told {
            folders: ids
                .iter()
                .map(|id| (id.to_string(), known.clone()))
                .collect(),
        }
    }
}

impl Seen {
    fn news(&mut self, name: &str, s: &FolderStatus) -> Vec<Notice> {
        // Before the first scan of a run a stopped folder looks fine.
        if !s.scanned {
            return Vec::new();
        }
        let mut kinds = Vec::new();

        let stopped = s.stopped.is_some();
        if stopped && !self.stopped {
            kinds.push(NoticeKind::Stopped);
        }
        self.stopped = stopped;

        let waits = s.guard_waiting.is_some();
        if waits && !self.approval {
            kinds.push(NoticeKind::Approval);
        }
        // While changes are still wanted the guard may close again over
        // the same ones, after a restart for example.
        self.approval = waits || (self.approval && s.needs > 0);

        if s.conflicts > self.conflicts {
            if s.updated_at.saturating_sub(self.conflict_at) >= CONFLICT_EVERY_NS {
                kinds.push(NoticeKind::Conflict);
                self.conflicts = s.conflicts;
                self.conflict_at = s.updated_at;
            }
        } else {
            self.conflicts = s.conflicts;
        }

        if !self.synced && in_sync(s) {
            self.synced = true;
            kinds.push(NoticeKind::FirstSync);
        }

        if std::mem::take(&mut self.known) {
            // It met a device before: its first sync is old news.
            self.synced |= !s.last_seen.is_empty();
            self.conflicts = s.conflicts;
            self.conflict_at = 0;
            return Vec::new();
        }
        kinds.into_iter().map(|k| notice(k, name, s)).collect()
    }
}

/// Idle with a device that is here, has everything, and has been quiet
/// long enough to mean it (see `run::settled`).
fn in_sync(s: &FolderStatus) -> bool {
    s.idle
        && s.stopped.is_none()
        && !s.paused
        && s.peers.iter().any(|p| p.connected && p.caught_up)
        && s.last_frame_at > 0
        && s.updated_at - s.last_frame_at >= SETTLED_FOR.as_nanos() as i64
}

fn notice(kind: NoticeKind, name: &str, s: &FolderStatus) -> Notice {
    // "Folder", since the default one is itself named Syncmax.
    let (word, title, text) = match kind {
        NoticeKind::Conflict => (
            "conflict",
            format!("Conflict in {name}"),
            "Two devices changed the same file. Both versions are kept; open Syncmax to choose."
                .to_string(),
        ),
        NoticeKind::Stopped => (
            "stopped",
            format!("Folder {name} stopped syncing"),
            "The folder was moved, removed or is not connected. Your other devices keep their files."
                .to_string(),
        ),
        NoticeKind::Approval => (
            "approval",
            format!("Folder {name}: many changes held back"),
            // Nothing can approve them yet (docs/PENDING.md), so this does
            // not ask the user to.
            format!(
                "{} changes from your other devices would replace or delete files here. Syncmax holds them back, and your files here stay as they are.",
                s.guard_waiting.unwrap_or_default()
            ),
        ),
        NoticeKind::FirstSync => (
            "first-sync",
            format!("Folder {name} is in sync"),
            "The first sync is done.".to_string(),
        ),
    };
    Notice {
        kind,
        // Windows allows 64 characters; a folder id has 32 or more.
        tag: format!("{word}-{}", s.folder.get(..16).unwrap_or(&s.folder)),
        title,
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syncmax_daemon::status::PeerLine;

    const SEC: i64 = 1_000_000_000;

    /// A healthy, scanned folder that met no device.
    fn status(at_secs: i64) -> FolderStatus {
        FolderStatus {
            device: "d".into(),
            folder: "0123456789abcdef0123".into(),
            name: "old name".into(),
            path: "p".into(),
            local_seq: 1,
            needs: 0,
            not_applied: 0,
            not_sent: 0,
            ignored: 0,
            ignored_incoming: 0,
            in_flight: 0,
            idle: true,
            state_hash: String::new(),
            held: vec![],
            guard_waiting: None,
            stopped: None,
            peers: vec![],
            last_seen: Default::default(),
            conflicts: 0,
            paused: false,
            last_frame_at: 0,
            scanned: true,
            udp_tx: 0,
            udp_rx: 0,
            last_error: None,
            updated_at: (1_000_000 + at_secs) * SEC,
        }
    }

    fn kinds(seen: &mut Seen, s: &FolderStatus) -> Vec<NoticeKind> {
        seen.news("Docs", s).into_iter().map(|n| n.kind).collect()
    }

    #[test]
    fn a_stop_is_told_once_until_the_folder_is_back() {
        let mut seen = Seen::default();
        let mut gone = status(0);
        gone.stopped = Some("missing".into());
        let n = seen.news("Docs", &gone);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].title, "Folder Docs stopped syncing");
        assert_eq!(n[0].tag, "stopped-0123456789abcdef");
        assert!(kinds(&mut seen, &gone).is_empty());

        // A new run writes a status before its first scan. It must not
        // read as "back", or every background job would tell it again.
        let mut fresh = status(1);
        fresh.scanned = false;
        assert!(kinds(&mut seen, &fresh).is_empty());
        assert!(kinds(&mut seen, &gone).is_empty());

        assert!(kinds(&mut seen, &status(2)).is_empty());
        assert_eq!(kinds(&mut seen, &gone), [NoticeKind::Stopped]);
    }

    #[test]
    fn an_approval_is_told_once_while_the_same_changes_wait() {
        let mut seen = Seen::default();
        let mut s = status(0);
        (s.needs, s.idle, s.guard_waiting) = (60, false, Some(60));
        let n = seen.news("Docs", &s);
        assert_eq!(n[0].kind, NoticeKind::Approval);
        assert!(n[0].text.starts_with("60 changes"), "{}", n[0].text);
        // After a restart the needs are there before the guard looks.
        s.guard_waiting = None;
        assert!(kinds(&mut seen, &s).is_empty());
        s.guard_waiting = Some(61);
        assert!(kinds(&mut seen, &s).is_empty());
        // Approved and applied; the next one is news.
        assert!(kinds(&mut seen, &status(1)).is_empty());
        assert_eq!(kinds(&mut seen, &s), [NoticeKind::Approval]);
    }

    #[test]
    fn conflicts_that_come_one_after_the_other_make_one_notice() {
        let mut seen = Seen::default();
        let with = |at, n| {
            let mut s = status(at);
            s.conflicts = n;
            s
        };
        assert_eq!(kinds(&mut seen, &with(0, 1)), [NoticeKind::Conflict]);
        assert!(kinds(&mut seen, &with(5, 4)).is_empty());
        // Still more than was told once the time is up: told, not lost.
        assert_eq!(kinds(&mut seen, &with(601, 4)), [NoticeKind::Conflict]);
        assert!(kinds(&mut seen, &with(1300, 4)).is_empty());
        // Resolving is no news; a new one after it is.
        assert!(kinds(&mut seen, &with(1301, 0)).is_empty());
        assert_eq!(kinds(&mut seen, &with(1302, 1)), [NoticeKind::Conflict]);
    }

    #[test]
    fn the_first_sync_is_told_once_and_only_when_it_is_done() {
        let mut seen = Seen::default();
        let mut s = status(0);
        // Idle without a device is not a sync.
        assert!(kinds(&mut seen, &s).is_empty());
        s.peers = vec![PeerLine {
            device: "a".into(),
            connected: true,
            caught_up: true,
        }];
        // Just linked: both sides look idle until the first index arrives.
        s.last_frame_at = s.updated_at - SEC / 2;
        assert!(kinds(&mut seen, &s).is_empty());
        s.last_frame_at = s.updated_at - 2 * SEC;
        assert_eq!(kinds(&mut seen, &s), [NoticeKind::FirstSync]);
        assert!(kinds(&mut seen, &s).is_empty());
    }

    #[test]
    fn a_folder_from_before_notices_brings_no_old_news() {
        let mut seen = Told::starting(&["f"]).folders.remove("f").unwrap();
        let mut s = status(0);
        s.conflicts = 3;
        s.last_seen.insert("a".into(), 1);
        assert!(kinds(&mut seen, &s).is_empty());
        assert!(seen.synced);
        s.conflicts = 4;
        s.updated_at += SEC;
        assert_eq!(kinds(&mut seen, &s), [NoticeKind::Conflict]);
    }
}
