//! What the Syncmax app calls. The UI never touches disk or network: it
//! asks an [`App`] to set the device up, add folders, run the daemon in
//! this process, pair, and report status.
//!
//! One `App` per home. It holds the home lock for its whole life, so a
//! `syncmax` command or a second app cannot change the home under it. The
//! calls block; the bridge runs them off the UI thread.

mod approval;
mod device;
mod files;
mod history;
mod logfile;
mod moves;
mod notices;
mod pair;
mod pause;
mod remove;
mod report;
mod rules;
mod run;
mod startup;
mod thumb;
mod toast;
mod upload;
mod view;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use syncmax_daemon::config::Home;
use syncmax_daemon::daemon::{FolderCalls, FolderGates, PairInbox};
use syncmax_daemon::rules::Conditions;

pub use device::{AppSettings, Theme};
pub use files::{DirItem, FileBytes, FileItem, FilePage, FileQuery, FileSort, MAX_PAGE};
pub use history::{ActivityView, ConflictView, SideView, VersionView};
pub use logfile::log_to_file;
pub use moves::Moved;
pub use notices::{Notice, NoticeKind};
pub use pair::lan_ip;
pub use remove::Removed;
pub use run::SyncReport;
pub use startup::{
    MINIMISED_ARG, RUN_KEY, RUN_VALUE, Startup, parse_run_command, run_command, set_startup_at,
    startup_at,
};
pub use syncmax_daemon::engine::{
    ActivityQuery, DEFAULT_KEEP_DAYS, DEFAULT_PATTERNS, Direction, Guarded, HistorySettings,
    IgnoreSettings, Keep,
};
pub use syncmax_daemon::opener::{Opened, Opener, StdOpener};
pub use syncmax_daemon::pairing::{Offer, Outcome};
pub use syncmax_daemon::places::{Parent, default_parent};
pub use syncmax_daemon::rules::{Facts, Rules, Wait};
pub use syncmax_daemon::{MAX_DEVICE_NAME, default_home};
pub use thumb::thumbnail;
pub use toast::show_toast;
pub use upload::{Added, Source};
pub use view::{FolderView, PeerView};

/// The port a desktop listens on unless told otherwise. Fixed, so a phone
/// that paired once finds the PC again after a restart (A: unassigned).
pub const DEFAULT_PORT: u16 = 45170;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Daemon(#[from] syncmax_daemon::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// From a folder's engine; a refusal carries a sentence for the user.
    #[error(transparent)]
    Engine(#[from] syncmax_daemon::engine::Error),
    #[error("{0}")]
    State(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Whether a pairing code shares a folder (true) or asks for one (false).
pub fn code_gives(code: &str) -> Result<bool> {
    let c: syncmax_daemon::PairCode = code
        .parse()
        .map_err(|e: syncmax_daemon::net::Error| Error::State(e.to_string()))?;
    Ok(c.mode == syncmax_daemon::Mode::Gives)
}

/// Who this device is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    /// False for a device that only dials out (a phone).
    pub listens: bool,
    /// The port it listens on; 0 for one that only dials out.
    pub port: u16,
}

pub struct App {
    home: Home,
    _lock: std::fs::File,
    rt: tokio::runtime::Runtime,
    opener: Arc<dyn Opener>,
    daemon: Mutex<Option<run::Running>>,
    /// The UI asked for the daemon to run (start without a later stop).
    /// A background `sync_once` then leaves it running when it ends.
    wanted: std::sync::atomic::AtomicBool,
    /// Bounded runs (`sync_once`, `sync_folder_now`) going on now.
    busy: std::sync::atomic::AtomicUsize,
    pair_inbox: PairInbox,
    /// The running daemon's folder threads, for history and conflict calls.
    calls: FolderCalls,
    /// The running daemon's folder gates, to pause and resume (D25).
    gates: FolderGates,
    /// What the device is on now, for network and power rules (D29).
    conditions: Arc<Conditions>,
    /// [`App::follow_system`] started its reader.
    following: std::sync::atomic::AtomicBool,
    /// Set when the app closes, to end the reader.
    closing: Arc<std::sync::atomic::AtomicBool>,
    /// Held while a call reads, changes and saves the config, so two such
    /// calls (a pairing and a pause) cannot lose each other's change.
    /// Taken before the daemon lock, never after it.
    config: Mutex<()>,
    pending: Mutex<Option<pair::Pending>>,
    /// Held while files are being removed from this device (D47).
    removing: Mutex<()>,
    /// What the user was told (G5), once read; also lets one caller at a
    /// time look for news.
    told: Mutex<Option<notices::Told>>,
}

impl App {
    /// Open the home at `home` (created if missing) and lock it.
    pub fn open(home: impl Into<PathBuf>, opener: Arc<dyn Opener>) -> Result<Self> {
        let home = Home(home.into());
        let lock = home.lock()?;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        Ok(Self {
            home,
            _lock: lock,
            rt,
            opener,
            daemon: Mutex::new(None),
            wanted: std::sync::atomic::AtomicBool::new(false),
            busy: std::sync::atomic::AtomicUsize::new(0),
            pair_inbox: Arc::new(Mutex::new(None)),
            calls: FolderCalls::default(),
            removing: Mutex::new(()),
            gates: FolderGates::default(),
            conditions: Arc::new(Conditions::default()),
            following: std::sync::atomic::AtomicBool::new(false),
            closing: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            config: Mutex::new(()),
            told: Mutex::new(None),
            pending: Mutex::new(None),
        })
    }

    pub fn home(&self) -> &Path {
        &self.home.0
    }

    pub fn is_set_up(&self) -> bool {
        self.home.config_path().exists()
    }

    /// Make this device's key and config. `listen` None makes a device that
    /// only dials out (a phone); a desktop listens on all interfaces at
    /// [`DEFAULT_PORT`] or the address given.
    pub fn set_up(&self, name: &str, listen: Option<SocketAddr>) -> Result<DeviceInfo> {
        let addr = listen.unwrap_or_else(|| "0.0.0.0:0".parse().expect("valid"));
        syncmax_daemon::init(&self.home, name, addr)?;
        self.device()
    }

    pub fn device(&self) -> Result<DeviceInfo> {
        let cfg = self.home.load()?;
        Ok(DeviceInfo {
            id: self.home.key()?.id().to_string(),
            name: cfg.name,
            listens: cfg.listen.port() != 0,
            port: cfg.listen.port(),
        })
    }

    /// Start syncing a folder. `location` is a path, or a location the
    /// opener understands (a SAF tree URI). Restarts a running daemon so it
    /// picks the folder up.
    pub fn add_folder(&self, location: &str, name: Option<&str>) -> Result<FolderView> {
        let config = self.config.lock().expect("config lock");
        let fc = self.restarting(|| {
            Ok(syncmax_daemon::folder_add(
                &self.home,
                Path::new(location),
                name,
                self.opener.clone(),
            )?)
        })?;
        drop(config);
        self.folders()?
            .into_iter()
            .find(|f| f.id == fc.id)
            .ok_or_else(|| Error::State("the new folder is missing".into()))
    }

    /// Start syncing a new folder called `name` at `parent/name`, made if
    /// missing (the default folder, D26). Refused before anything is made
    /// if the name is taken or cannot be a folder name.
    pub fn add_folder_in(&self, parent: &Path, name: &str) -> Result<FolderView> {
        if self.home.load()?.folders.iter().any(|f| f.name == name) {
            return Err(Error::State(format!("a folder named {name} already syncs")));
        }
        let dir = syncmax_daemon::places::new_folder_dir(parent, name)?;
        let location = dir
            .to_str()
            .ok_or_else(|| Error::State(format!("{} is not valid text", dir.display())))?;
        self.add_folder(location, Some(name))
    }

    pub fn rename_folder(&self, id: &str, name: &str) -> Result<()> {
        let _config = self.config.lock().expect("config lock");
        self.restarting(|| Ok(syncmax_daemon::folder_rename(&self.home, id, name)?))
    }

    pub fn remove_folder(&self, id: &str) -> Result<()> {
        let _config = self.config.lock().expect("config lock");
        self.restarting(|| Ok(syncmax_daemon::folder_remove(&self.home, id)?))
    }

    /// Stop sharing a folder with a device (by id), here and, as the news
    /// spreads, on every device in the folder (D62). Its files stay.
    pub fn remove_device(&self, folder: &str, device: &str) -> Result<()> {
        let _config = self.config.lock().expect("config lock");
        self.restarting(|| Ok(syncmax_daemon::members::remove(&self.home, folder, device)?))
    }

    pub fn set_direction(&self, folder: &str, mode: Direction) -> Result<()> {
        self.with_engine(
            folder,
            Box::new(move |e| {
                e.set_direction(mode, syncmax_daemon::folder::now())
                    .map(drop)
            }),
        )
    }

    /// Change what this device leaves out of `folder` (D28). A pattern
    /// that is not valid is refused with its text.
    pub fn set_ignores(&self, folder: &str, settings: IgnoreSettings) -> Result<()> {
        self.with_engine(
            folder,
            Box::new(move |e| {
                let now = syncmax_daemon::folder::now();
                e.set_ignores(settings, now)?;
                // Count what is left out and pick up files that stop
                // being ignored now, not at the next rescan.
                e.scan(now).map(drop)
            }),
        )
    }

    pub fn push_mine(&self, folder: &str) -> Result<()> {
        self.with_engine(
            folder,
            Box::new(|e| e.push_mine(syncmax_daemon::folder::now()).map(drop)),
        )
    }

    pub fn undo_local(&self, folder: &str) -> Result<()> {
        self.with_engine(
            folder,
            Box::new(|e| e.undo_local(syncmax_daemon::folder::now()).map(drop)),
        )
    }

    /// Every folder with its latest status.
    pub fn folders(&self) -> Result<Vec<FolderView>> {
        let gates = self.gates.lock().expect("folder gates lock").clone();
        view::folders(&self.home, &gates, &self.conditions)
    }

    /// Run `f` with the daemon stopped, and start it again afterwards if it
    /// was running.
    fn restarting<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let was_running = self.stop_daemon()?;
        let out = f();
        if was_running {
            self.start_with_config_locked()?;
        }
        out
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.closing
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Err(e) = self.stop_daemon() {
            syncmax_types::log!("stopping the daemon", "{e}");
        }
    }
}
