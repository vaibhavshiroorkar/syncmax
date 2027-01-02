//! The sync daemon and the device's home: config, folders, pairing and
//! status. The `syncmax` command and the app both build on it.
//!
//! Functions that change the home expect the caller to hold its lock
//! ([`config::Home::lock`]) for the whole time: the CLI per command, the app
//! for as long as it runs. They return values and print nothing.

pub mod cloud;
pub mod config;
pub mod daemon;
pub mod folder;
pub mod members;
pub mod opener;
pub mod pairing;
pub mod places;
pub mod rules;
pub mod status;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use config::{CloudConf, Config, FolderConf, Home, hex};
use opener::Opener;
use syncmax_crypto::{DeviceKey, FolderKey};
use syncmax_index::HistoryRow;
use syncmax_types::{DeviceId, FolderId};

pub use syncmax_engine as engine;
pub use syncmax_engine::ScanReport;
pub use syncmax_net as net;
pub use syncmax_net::Node;
pub use syncmax_net::pair::{Mode, PairCode};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Config(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("index: {0}")]
    Db(#[from] syncmax_index::DbError),
    #[error("engine: {0}")]
    Engine(String),
    #[error(transparent)]
    Net(#[from] syncmax_net::Error),
    #[error(transparent)]
    Crypto(#[from] syncmax_crypto::Error),
    #[error("cloud: {0}")]
    Cloud(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Make the device key and an empty config. Returns the device id.
pub fn init(home: &Home, name: &str, listen: SocketAddr) -> Result<DeviceId> {
    if home.config_path().exists() {
        return Err(Error::Config(format!(
            "{} is already set up",
            home.0.display()
        )));
    }
    let key = DeviceKey::load_or_create(&home.key_path())?;
    home.save(&Config {
        names: Default::default(),
        name: name.to_string(),
        listen,
        folders: Vec::new(),
        peers: Vec::new(),
        clouds: Vec::new(),
    })?;
    Ok(key.id())
}

/// Start syncing a folder with a new random id and key. `location` is a
/// path, or anything `opener` understands; it is stored as given.
pub fn folder_add(
    home: &Home,
    location: &Path,
    name: Option<&str>,
    opener: Arc<dyn Opener>,
) -> Result<FolderConf> {
    let _writing = home.writing();
    let mut cfg = home.load()?;
    cfg.check_free(location)?;
    let me = home.key()?.id();
    let name = name.map(str::to_string).unwrap_or_else(|| {
        places::default_name(location, |n| cfg.folders.iter().any(|f| f.name == n))
    });
    if cfg.folders.iter().any(|f| f.name == name) {
        return Err(Error::Config(format!("a folder named {name} exists")));
    }
    let fc = FolderConf {
        id: FolderId(rand::random()).to_string(),
        key: hex(&FolderKey::generate().0),
        name,
        path: location.to_path_buf(),
        paused: false,
        rules: None,
        since: 0,
        removed: Default::default(),
        left: None,
    };
    cfg.folders.push(fc.clone());
    folder::create(&daemon::spec(
        home,
        &cfg,
        me,
        cfg.folders.len() - 1,
        opener,
    )?)?;
    home.save(&cfg)?;
    Ok(fc)
}

/// Change the local label without moving the folder.
pub fn folder_rename(home: &Home, id: &str, name: &str) -> Result<()> {
    let _writing = home.writing();
    let mut cfg = home.load()?;
    let name = name.trim();
    places::check_name(name)?;
    if name.is_empty() || name.contains(char::is_control) {
        return Err(Error::Config("Enter a folder name on one line.".into()));
    }
    if cfg.folders.iter().any(|f| f.id != id && f.name == name) {
        return Err(Error::Config(format!("a folder named {name} exists")));
    }
    let f = cfg
        .folders
        .iter_mut()
        .find(|f| f.id == id)
        .ok_or_else(|| Error::Config(format!("no folder with id {id}")))?;
    f.name = name.into();
    home.save(&cfg)
}

/// The longest device name, in characters. Pairing sends the name in one
/// small message; this keeps it well inside that and on one line of a card.
pub const MAX_DEVICE_NAME: usize = 64;

/// Change this device's name. Devices paired earlier keep the name they
/// learned at pairing (it only travels then); new pairings get this one.
pub fn device_rename(home: &Home, name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() || name.contains(char::is_control) {
        return Err(Error::Config("Enter a device name on one line.".into()));
    }
    if name.chars().count() > MAX_DEVICE_NAME {
        return Err(Error::Config(format!(
            "Use at most {MAX_DEVICE_NAME} characters for the device name."
        )));
    }
    let _writing = home.writing();
    let mut cfg = home.load()?;
    cfg.name = name.into();
    home.save(&cfg)
}

/// Detach a folder without opening its storage.
pub fn folder_remove(home: &Home, id: &str) -> Result<()> {
    let _writing = home.writing();
    let mut cfg = home.load()?;
    let i = cfg
        .folders
        .iter()
        .position(|f| f.id == id)
        .ok_or_else(|| Error::Config(format!("no folder with id {id}")))?;
    cfg.folders.remove(i);
    cfg.peers.retain_mut(|p| {
        p.folders.retain(|f| f != id);
        !p.folders.is_empty()
    });
    cfg.clouds.retain_mut(|c| {
        c.folders.retain(|f| f != id);
        !c.folders.is_empty()
    });
    home.save(&cfg)
}

/// Turn auto sync off (`paused`) or on for a folder on this device, by
/// name (None if there is one). A running daemon reads it at its next
/// start; the app also flips the running folder's gate (D25).
pub fn folder_set_paused(home: &Home, name: Option<&str>, paused: bool) -> Result<FolderConf> {
    let _writing = home.writing();
    let mut cfg = home.load()?;
    let i = folder_index(&cfg, name)?;
    cfg.folders[i].paused = paused;
    home.save(&cfg)?;
    Ok(cfg.folders[i].clone())
}

/// Set a folder's network and power rules on this device (D29) while
/// the daemon is stopped.
pub fn folder_set_rules(
    home: &Home,
    name: Option<&str>,
    rules: rules::Rules,
) -> Result<FolderConf> {
    let _writing = home.writing();
    let mut cfg = home.load()?;
    let i = folder_index(&cfg, name)?;
    cfg.folders[i].rules = Some(rules);
    home.save(&cfg)?;
    Ok(cfg.folders[i].clone())
}

/// Open one folder's engine for an offline command.
/// Open by folder name while the caller holds the home lock.
pub fn engine_for(
    home: &Home,
    name: Option<&str>,
    opener: Arc<dyn Opener>,
) -> Result<syncmax_engine::Engine<folder::FolderFs>> {
    let cfg = home.load()?;
    let i = folder_index(&cfg, name)?;
    open_at(home, &cfg, i, opener)
}

/// Open a folder's engine by its id, for a call while the daemon is
/// stopped. The caller makes sure the daemon cannot start meanwhile.
pub fn open_folder(
    home: &Home,
    id: &str,
    opener: Arc<dyn Opener>,
) -> Result<syncmax_engine::Engine<folder::FolderFs>> {
    let cfg = home.load()?;
    let i = cfg
        .folders
        .iter()
        .position(|f| f.id == id)
        .ok_or_else(|| Error::Config(format!("no folder with id {id}")))?;
    open_at(home, &cfg, i, opener)
}

fn open_at(
    home: &Home,
    cfg: &Config,
    i: usize,
    opener: Arc<dyn Opener>,
) -> Result<syncmax_engine::Engine<folder::FolderFs>> {
    let me = home.key()?.id();
    Ok(folder::open(&daemon::spec(home, cfg, me, i, opener)?)?.0)
}

/// The folder a command names; with one folder the name may be left out.
pub fn folder_index(cfg: &Config, name: Option<&str>) -> Result<usize> {
    match name {
        Some(n) => cfg.folders.iter().position(|f| f.name == n),
        None if cfg.folders.len() == 1 => Some(0),
        None => None,
    }
    .ok_or_else(|| Error::Config("name the folder with --folder".into()))
}

/// Sync a folder through a cloud store as well (M3). Adding a second
/// folder to a store keeps its settings, which must match.
pub fn cloud_add(home: &Home, c: CloudConf, folder: Option<&str>) -> Result<CloudConf> {
    let _writing = home.writing();
    let mut cfg = home.load()?;
    let fid = cfg.folders[folder_index(&cfg, folder)?].id.clone();
    let known = ["fs", "webdav", "s3", "gdrive", "onedrive"];
    if !known.contains(&c.scheme.as_str()) {
        return Err(Error::Config(format!(
            "cloud scheme {} unknown; use one of {known:?}",
            c.scheme
        )));
    }
    let out = match cfg.clouds.iter_mut().find(|x| x.name == c.name) {
        Some(x) if x.scheme != c.scheme || x.options != c.options => {
            return Err(Error::Config(format!(
                "cloud {} exists with other settings",
                c.name
            )));
        }
        Some(x) => {
            if !x.folders.contains(&fid) {
                x.folders.push(fid);
            }
            x.gc |= c.gc;
            x.clone()
        }
        None => {
            let mut c = c;
            c.folders = vec![fid];
            cfg.clouds.push(c.clone());
            c
        }
    };
    home.save(&cfg)?;
    Ok(out)
}

/// Scan once. Returns the report and why the folder stopped, if it did.
pub fn scan(
    home: &Home,
    folder: Option<&str>,
    opener: Arc<dyn Opener>,
) -> Result<(ScanReport, Option<String>)> {
    let mut e = engine_for(home, folder, opener)?;
    let r = e.scan(folder::now())?;
    let stopped = e.status()?.stopped;
    Ok((r, stopped))
}

pub fn history_list(
    home: &Home,
    folder: Option<&str>,
    path: Option<&str>,
    opener: Arc<dyn Opener>,
) -> Result<Vec<HistoryRow>> {
    Ok(engine_for(home, folder, opener)?.history(path)?)
}

/// Put a kept version back; returns the path it went to.
/// Read the folder's history settings, or set them and prune (D31).
/// Returns the settings now and how many versions the change removed.
pub fn history_settings(
    home: &Home,
    folder: Option<&str>,
    set: Option<syncmax_engine::HistorySettings>,
    opener: Arc<dyn Opener>,
) -> Result<(syncmax_engine::HistorySettings, usize)> {
    let mut e = engine_for(home, folder, opener)?;
    let gone = match set {
        Some(s) => e.set_history_settings(s, folder::now())?,
        None => 0,
    };
    Ok((e.history_settings(), gone))
}

/// Remove every kept version of the folder here; returns how many.
pub fn history_empty(home: &Home, folder: Option<&str>, opener: Arc<dyn Opener>) -> Result<usize> {
    Ok(engine_for(home, folder, opener)?.empty_history()?)
}

pub fn history_restore(
    home: &Home,
    folder: Option<&str>,
    id: i64,
    opener: Arc<dyn Opener>,
) -> Result<String> {
    Ok(engine_for(home, folder, opener)?.restore(id)?)
}

/// Where a home lives when none is given.
pub fn default_home() -> PathBuf {
    std::env::var_os("SYNCMAX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("syncmax")))
        .or_else(|| std::env::var_os("HOME").map(|d| PathBuf::from(d).join(".syncmax")))
        .unwrap_or_else(|| PathBuf::from(".syncmax"))
}
