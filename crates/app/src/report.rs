//! The diagnostic report (G10): text the user can read, save and attach to
//! a bug report, which is public. So it is built from numbers, switches
//! and fixed words only. Names, paths, ids, addresses and keys never go
//! in; there is no step that removes them afterwards.

use std::fmt::Write;

use syncmax_types::time::utc_parts;

use crate::logfile::{os_error, tail};
use crate::view::FolderView;
use crate::{App, Direction, Result};

const LOG_LINES: usize = 300;

impl App {
    /// `os` is the system's own version text, from the caller.
    pub fn diagnostics(&self, version: &str, os: &str) -> Result<String> {
        let mut out = String::new();
        let (y, mo, d, h, mi, _) = utc_parts(syncmax_daemon::folder::now());
        let s = self.app_settings()?;
        let device = self.device()?;
        let folders = self.folders()?;
        // Writing to a String cannot fail.
        let _ = writeln!(
            out,
            "Syncmax diagnostic report\n\
             No names, paths, device IDs, addresses or keys are in here.\n\n\
             Made: {y:04}-{mo:02}-{d:02} {h:02}:{mi:02} UTC\n\
             Version: {version}\n\
             System: {} {}, {os}\n\
             Accepts connections: {}\n\
             Syncing: {}\n\
             Update check: {}\n\
             Notifications: conflicts {}, stopped {}, held back {}, first sync {}\n\n\
             Folders: {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            yes(device.listens),
            yes(self.is_running()),
            on(s.check_updates),
            on(s.notify_conflicts),
            on(s.notify_stopped),
            on(s.notify_approval),
            on(s.notify_first_sync),
            folders.len(),
        );
        for (i, f) in folders.iter().enumerate() {
            folder(&mut out, i + 1, f);
        }
        let log = tail(self.home(), LOG_LINES)?;
        let _ = writeln!(
            out,
            "\nLog: the last {} lines, without their details",
            log.len()
        );
        for l in log {
            let _ = writeln!(out, "{l}");
        }
        Ok(out)
    }
}

fn folder(out: &mut String, n: usize, f: &FolderView) {
    let kind = if f.location.starts_with("content://") {
        "Android folder"
    } else {
        "path"
    };
    let direction = match f.direction {
        Direction::TwoWay => "two-way",
        Direction::SendOnly => "send only",
        Direction::ReceiveOnly { .. } => "receive only",
    };
    let error = match &f.last_error {
        None => "none".to_string(),
        Some(e) => os_error(e).map_or("yes".into(), |n| format!("yes (os error {n})")),
    };
    let _ = writeln!(
        out,
        "\nFolder {n}: {kind}, {direction}\n  \
         state: has run {}, idle {}, paused {}, stopped {}, rules waiting {}\n  \
         to fetch {}, in flight {}, not applied {}, not sent {}, held names {}, changes held back {}\n  \
         conflicts {}, ignored {}, kept versions {} ({} bytes)\n  \
         last error: {error}",
        yes(f.has_status),
        yes(f.idle),
        yes(f.paused),
        yes(f.stopped.is_some()),
        f.waiting.len(),
        f.needs,
        f.in_flight,
        f.not_applied,
        f.not_sent,
        f.held.len(),
        f.guard_waiting.unwrap_or_default(),
        f.conflicts,
        f.ignored,
        f.history_versions,
        f.history_bytes,
    );
    for (i, p) in f.peers.iter().enumerate() {
        let _ = writeln!(
            out,
            "  device {}: connected {}, has everything {}, met before {}",
            i + 1,
            yes(p.connected),
            yes(p.caught_up),
            yes(p.last_seen > 0),
        );
    }
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

fn on(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}
