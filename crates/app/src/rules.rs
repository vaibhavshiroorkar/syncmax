//! Network and power rules per folder (D29, docs/plans/folder-options.md
//! row 3b). The setting lives in the config, as a pause does (D25); the
//! device's facts live in one [`Conditions`] that every folder gate reads,
//! so a change of network or power reaches every folder within a tick.

use std::sync::atomic::Ordering;

use syncmax_daemon::rules::{self, Facts, Rules};

use crate::{App, Error, Result};

impl App {
    /// What the device is on now. Android's Kotlin side calls this on
    /// every change (over JNI); tests call it to flip a rule.
    pub fn set_conditions(&self, facts: Facts) {
        self.conditions.set(facts);
    }

    /// Keep the conditions current from the OS on a thread, until the app
    /// closes. For the Windows app; refused where Syncmax cannot read the
    /// state itself, and then folders with rules wait ("Checking"). Calling
    /// it again does nothing.
    pub fn follow_system(&self) -> Result<()> {
        if self.following.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        rules::follow_system(self.conditions.clone(), self.closing.clone()).map_err(|e| {
            self.following.store(false, Ordering::SeqCst);
            Error::State(e)
        })
    }

    /// Set a folder's network and power rules on this device. Saved in the
    /// config and applied to the running daemon at once, as a pause is.
    pub fn set_rules(&self, folder: &str, rules: Rules) -> Result<()> {
        let _config = self.config.lock().expect("config lock");
        let _daemon = self.daemon.lock().expect("daemon lock");
        let _writing = self.home.writing();
        let mut cfg = self.home.load()?;
        let f = cfg
            .folders
            .iter_mut()
            .find(|f| f.id == folder)
            .ok_or_else(|| Error::State(format!("no folder with id {folder}")))?;
        f.rules = Some(rules);
        self.home.save(&cfg)?;
        if let Some(g) = self.gates.lock().expect("folder gates lock").get(folder) {
            g.set_rules(rules);
        }
        Ok(())
    }

    /// What a background job may wait for (WorkManager constraints): the
    /// rules every live, shared folder has. A job that waited for more
    /// would leave a folder behind; one that waits for less only wakes
    /// for nothing.
    pub fn background_rules(&self) -> Result<Rules> {
        let cfg = self.home.load()?;
        let shared = |id: &str| cfg.peers.iter().any(|p| p.folders.iter().any(|f| f == id));
        Ok(Rules::common(
            cfg.folders
                .iter()
                .filter(|f| !f.paused && shared(&f.id))
                .map(|f| f.rules()),
        ))
    }
}
