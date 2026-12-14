//! The `syncmax` command: set up a device, add and pair folders, run the
//! daemon, and look at status and history.
//!
//! Commands other than `run` and `status` hold the home lock, so they run
//! while the daemon is stopped. A control channel to a running daemon is a
//! follow-up (PENDING).

pub mod config;
pub mod daemon;
pub mod folder;
pub mod pairing;
pub mod status;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use config::{Config, FolderConf, Home, hex};
use syncmax_crypto::{DeviceKey, FolderKey};
use syncmax_types::FolderId;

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
}

pub type Result<T> = std::result::Result<T, Error>;

/// Make the device key and an empty config.
pub fn init(home: &Home, name: &str, listen: SocketAddr) -> Result<()> {
    let _lock = home.lock()?;
    if home.config_path().exists() {
        return Err(Error::Config(format!(
            "{} is already set up",
            home.0.display()
        )));
    }
    let key = DeviceKey::load_or_create(&home.key_path())?;
    home.save(&Config {
        name: name.to_string(),
        listen,
        folders: Vec::new(),
        peers: Vec::new(),
    })?;
    println!("device {} ({name})", key.id());
    Ok(())
}

/// Start syncing a folder with a new random id and key.
pub fn folder_add(home: &Home, path: &Path, name: Option<&str>) -> Result<()> {
    let _lock = home.lock()?;
    let mut cfg = home.load()?;
    let me = home.key()?.id();
    let path = std::path::absolute(path)?;
    let name = name.map(str::to_string).unwrap_or_else(|| {
        path.file_name()
            .map_or("folder".into(), |n| n.to_string_lossy().into_owned())
    });
    let id = FolderId(rand::random());
    cfg.folders.push(FolderConf {
        id: id.to_string(),
        key: hex(&FolderKey::generate().0),
        name: name.clone(),
        path: path.clone(),
    });
    folder::create(&daemon::spec(home, &cfg, me, cfg.folders.len() - 1)?)?;
    home.save(&cfg)?;
    println!("folder {name} ({id}) at {}", path.display());
    Ok(())
}

/// Open one folder's engine for an offline command.
fn engine_for(
    home: &Home,
    name: Option<&str>,
) -> Result<syncmax_engine::Engine<syncmax_fs::StdFs>> {
    let cfg = home.load()?;
    let me = home.key()?.id();
    let i = match name {
        Some(n) => cfg.folders.iter().position(|f| f.name == n),
        None if cfg.folders.len() == 1 => Some(0),
        None => None,
    }
    .ok_or_else(|| Error::Config("name the folder with --folder".into()))?;
    folder::open(&daemon::spec(home, &cfg, me, i)?)
}

pub fn scan(home: &Home, folder: Option<&str>) -> Result<()> {
    let _lock = home.lock()?;
    let mut e = engine_for(home, folder)?;
    let r = e.scan(folder::now())?;
    if let Some(why) = e.status()?.stopped {
        println!("stopped: {why}");
    }
    println!("{} change(s) recorded", r.changed.len());
    Ok(())
}

pub fn history_list(home: &Home, folder: Option<&str>, path: Option<&str>) -> Result<()> {
    let _lock = home.lock()?;
    let e = engine_for(home, folder)?;
    for h in e.history(path)? {
        println!(
            "{:>6}  {}  {}  ({}, {} bytes)",
            h.id, h.entry.path, h.stored, h.reason, h.entry.size
        );
    }
    Ok(())
}

pub fn history_restore(home: &Home, folder: Option<&str>, id: i64) -> Result<()> {
    let _lock = home.lock()?;
    let mut e = engine_for(home, folder)?;
    let at = e.restore(id)?;
    println!("restored to {at}");
    Ok(())
}

pub fn status(home: &Home) -> Result<()> {
    let all = status::read_all(&home.status_dir())?;
    if all.is_empty() {
        println!("no status yet: is the daemon running?");
    }
    for s in all {
        println!("{}", serde_json::to_string_pretty(&s).expect("serializes"));
    }
    Ok(())
}

/// Where a home lives when `--home` is not given.
pub fn default_home() -> PathBuf {
    std::env::var_os("SYNCMAX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("syncmax")))
        .or_else(|| std::env::var_os("HOME").map(|d| PathBuf::from(d).join(".syncmax")))
        .unwrap_or_else(|| PathBuf::from(".syncmax"))
}
