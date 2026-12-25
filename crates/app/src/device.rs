//! This device as a whole (docs/plans/app-settings.md, G1 and G15):
//! its name, the app's own settings, leaving every folder, and erasing
//! what Syncmax keeps here. Files in synced folders are never touched.

use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};

use crate::{App, Error, FileSort, Result};

/// The app's own settings file in the home. The daemon never reads it.
const SETTINGS_FILE: &str = "app.json";

/// Everything Syncmax keeps in a home, as [`App::erase_device`] removes it.
/// A list, not "everything in the folder": a home set by `SYNCMAX_HOME`
/// may sit next to the user's own files. `daemon.lock` stays: this app
/// holds it.
const ERASED: &[&str] = &[
    "config.json",
    "config.tmp",
    "device.key",
    "index",
    "status",
    "cloud",
    "removed",
    SETTINGS_FILE,
    "app.tmp",
    crate::notices::NOTICES_FILE,
    "notices.tmp",
    crate::logfile::LOGS_DIR,
];

/// Light or dark, or as the system says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Settings of the app on this device, not of any folder. A missing file
/// or field takes its default, so a newer app reads an older file.
/// Start with Windows is not here: the registry holds it (`startup.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: Theme,
    /// Closing the window keeps Syncmax syncing in the notification
    /// area (Windows); off, closing quits it.
    pub close_to_tray: bool,
    /// Ask GitHub once a day whether a newer version is out (G9). The
    /// app does the asking; the rest of these fields is its memory.
    pub check_updates: bool,
    /// When GitHub last answered, in ms since 1970; 0 for never.
    pub update_checked_ms: i64,
    /// The newer version the last check found, such as `0.3.0`.
    pub update_found: Option<String>,
    /// The version the user does not want to hear about.
    pub update_skipped: Option<String>,
    /// Which news makes a notification (G5), one switch per kind.
    pub notify_conflicts: bool,
    pub notify_stopped: bool,
    pub notify_approval: bool,
    pub notify_first_sync: bool,
    /// Android was asked for the notification permission once.
    pub notify_asked: bool,
    /// How the Files page shows a folder: its order, and tiles or rows.
    pub files_sort: FileSort,
    pub files_grid: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            close_to_tray: true,
            check_updates: true,
            update_checked_ms: 0,
            update_found: None,
            update_skipped: None,
            notify_conflicts: true,
            notify_stopped: true,
            notify_approval: true,
            notify_first_sync: true,
            notify_asked: false,
            files_sort: FileSort::Name,
            files_grid: false,
        }
    }
}

impl App {
    /// Change this device's name (G1). Devices paired earlier keep the
    /// name they know; new pairings learn this one.
    pub fn rename_device(&self, name: &str) -> Result<()> {
        let _config = self.config.lock().expect("config lock");
        self.restarting(|| Ok(syncmax_daemon::device_rename(&self.home, name)?))
    }

    /// The app's settings; the defaults if none were saved.
    pub fn app_settings(&self) -> Result<AppSettings> {
        let p = self.home.0.join(SETTINGS_FILE);
        match fs::read_to_string(&p) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| Error::State(format!("{}: {e}", p.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppSettings::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn set_app_settings(&self, s: &AppSettings) -> Result<()> {
        let _config = self.config.lock().expect("config lock");
        let text = serde_json::to_string_pretty(s).expect("settings serialize");
        syncmax_daemon::config::write_atomic(&self.home.0.join(SETTINGS_FILE), text.as_bytes())?;
        Ok(())
    }

    /// Stop syncing every folder here (G15). Files stay on this device and
    /// on the others, as with removing one folder (D30). Returns how many
    /// folders this device left.
    pub fn leave_all_folders(&self) -> Result<usize> {
        let _config = self.config.lock().expect("config lock");
        self.restarting(|| {
            let ids: Vec<String> = self
                .home
                .load()?
                .folders
                .into_iter()
                .map(|f| f.id)
                .collect();
            for id in &ids {
                syncmax_daemon::folder_remove(&self.home, id)?;
            }
            Ok(ids.len())
        })
    }

    /// Erase what Syncmax keeps on this device (G15): the device key, the
    /// config, every index and status, and the app's settings. The device
    /// is then new, with no folders and no pairings; files in folders stay,
    /// each with its `.syncmax` folder of history. Refused while a
    /// background sync runs, which would write into the home meanwhile.
    pub fn erase_device(&self) -> Result<()> {
        let _config = self.config.lock().expect("config lock");
        if self.busy.load(Ordering::SeqCst) > 0 {
            return Err(Error::State(
                "Syncmax is syncing in the background; try again in a minute.".into(),
            ));
        }
        self.wanted.store(false, Ordering::SeqCst);
        self.stop_daemon()?;
        self.pair_cancel();
        *self.pending.lock().expect("pending lock") = None;
        for name in ERASED {
            remove(&self.home.0.join(name))?;
        }
        *self.told.lock().expect("notices lock") = None;
        Ok(())
    }
}

/// Remove a file or a folder tree; a missing one is fine.
fn remove(p: &Path) -> Result<()> {
    let r = if p.is_dir() {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    };
    match r {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::State(format!("cannot remove {}: {e}", p.display()))),
    }
}
