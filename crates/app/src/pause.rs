//! Auto sync per folder: live or paused, Pause all, and "sync now" on a
//! paused folder (D25, docs/plans/folder-options.md step 1).
//!
//! The setting lives in the config, so it survives a restart. While the
//! daemon runs, each folder's gate carries it to the folder thread, its
//! links and its cloud threads at once: no restart, so other folders keep
//! their links.

use std::sync::Arc;
use std::time::Duration;

use syncmax_daemon::folder::Gate;

use crate::run::Run;
use crate::{App, Error, Result, SyncReport};

impl App {
    /// Turn auto sync off (`paused`) or back on for one folder.
    pub fn set_paused(&self, folder: &str, paused: bool) -> Result<()> {
        self.set_paused_where(paused, |id| id == folder)
            .and_then(|n| match n {
                0 => Err(Error::State(format!("no folder with id {folder}"))),
                _ => Ok(()),
            })
    }

    /// Pause or resume every folder (the tray and the app bar).
    pub fn set_all_paused(&self, paused: bool) -> Result<()> {
        self.set_paused_where(paused, |_| true).map(|_| ())
    }

    /// Save the setting for the folders `pick` chooses, then flip their
    /// gates if the daemon runs. Both under the daemon lock, so a daemon
    /// starting meanwhile reads the saved config. Returns how many.
    fn set_paused_where(&self, paused: bool, pick: impl Fn(&str) -> bool) -> Result<usize> {
        let _config = self.config.lock().expect("config lock");
        let _daemon = self.daemon.lock().expect("daemon lock");
        let _writing = self.home.writing();
        let mut cfg = self.home.load()?;
        let mut ids = Vec::new();
        for f in cfg.folders.iter_mut().filter(|f| pick(&f.id)) {
            f.paused = paused;
            ids.push(f.id.clone());
        }
        if ids.is_empty() {
            return Ok(0);
        }
        self.home.save(&cfg)?;
        let gates = self.gates.lock().expect("folder gates lock");
        for id in &ids {
            if let Some(g) = gates.get(id) {
                g.set_paused(paused);
            }
        }
        Ok(ids.len())
    }

    /// Sync one folder until it settles, as [`App::sync_once`] does for
    /// every live folder, then leave it as it was: a paused folder stays
    /// paused. Starts the daemon for the run if it is stopped.
    pub fn sync_folder_now(
        &self,
        folder: &str,
        budget: Duration,
        connect_wait: Duration,
    ) -> Result<SyncReport> {
        self.bounded(|| {
            self.start_daemon()?;
            let gate = self.gate(folder)?;
            gate.begin_once();
            let r = self.sync_until_settled(Run::Folder(folder), budget, connect_wait);
            gate.end_once();
            r
        })
    }

    fn gate(&self, folder: &str) -> Result<Arc<Gate>> {
        self.gates
            .lock()
            .expect("folder gates lock")
            .get(folder)
            .cloned()
            .ok_or_else(|| Error::State(format!("no folder with id {folder} runs")))
    }
}
