//! A device's home folder: key, config, indexes, status files.
//!
//! ```text
//! <home>/device.key            Ed25519 secret key (M2; OS key store later)
//! <home>/config.json           name, listen address, folders, peers
//! <home>/index/<folder>.db     SQLite index per folder
//! <home>/status/<folder>.json  written by the daemon, read by `status`
//! <home>/status/cloud/<folder>-<store>.json   the same, per cloud store
//! <home>/cloud/<store>-<folder>.db            what was read from a store
//! <home>/daemon.lock           held while a daemon or an offline command runs
//! <home>/removed/<folder>-<t>/ what a removed folder left, set aside on rejoin
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use syncmax_crypto::{DeviceKey, FolderKey};
use syncmax_types::{DeviceId, FolderId};

use crate::rules::Rules;
use crate::{Error, Result, places};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub name: String,
    pub listen: SocketAddr,
    #[serde(default)]
    pub folders: Vec<FolderConf>,
    #[serde(default)]
    pub peers: Vec<PeerConf>,
    #[serde(default)]
    pub clouds: Vec<CloudConf>,
    /// Names, by device id, of devices in a folder that this one cannot
    /// reach (two phones, D61): the log and conflict copies show them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderConf {
    pub id: String,
    /// Hex of the 32-byte folder key.
    pub key: String,
    pub name: String,
    pub path: PathBuf,
    /// Auto sync is off on this device: nothing goes in or out until the
    /// user resumes it or asks for one sync (D25).
    #[serde(default)]
    pub paused: bool,
    /// Network and power rules on this device (D29). None means this
    /// platform's default ([`Rules::platform_default`]), so a phone waits
    /// for Wi-Fi unless the user says otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<Rules>,
    /// When this device was let in, by the clock of the device that did it.
    /// Zero if it made the folder, or joined before 0.2.31.
    #[serde(default)]
    pub since: i64,
    /// Devices taken out of the folder, by id (D62). Passed on, so a list
    /// that still names one does not bring it back.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub removed: BTreeMap<String, Gone>,
    /// Set when another device took this one out. Never passed on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Gone>,
}

/// A device that was taken out of a folder (D62).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gone {
    pub name: String,
    /// The device that did it: id and name.
    pub by: String,
    pub by_name: String,
    /// Nanoseconds since 1970. The later of this and [`PeerConf::since`]
    /// counts.
    pub at: i64,
    /// Where the removed device could be dialed, to tell it.
    #[serde(default)]
    pub addr: Option<SocketAddr>,
}

impl FolderConf {
    /// The rules this folder follows here.
    pub fn rules(&self) -> Rules {
        self.rules.unwrap_or_else(Rules::platform_default)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PeerConf {
    pub id: String,
    pub name: String,
    /// Where the peer listens; None if this device only accepts from it.
    pub addr: Option<SocketAddr>,
    /// This device dials the peer. When both know each other's address,
    /// only the one with the smaller id dials, so a pair never holds two
    /// connections for one folder.
    pub dial: bool,
    /// Folder ids shared with this peer.
    pub folders: Vec<String>,
    /// When each was paired, by folder id, in nanoseconds since 1970.
    /// Empty for pairings from before 0.2.29.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub paired: BTreeMap<String, i64>,
    /// The same for a folder where another device told of it (D61).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub joined: BTreeMap<String, i64>,
    /// When it was let into each folder, as all its devices know it (D62).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub since: BTreeMap<String, i64>,
}

/// A cloud store some folders sync through (M3).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudConf {
    /// Names the store here and in its peer id.
    pub name: String,
    /// OpenDAL scheme: `fs`, `webdav`, `s3`, `gdrive` or `onedrive`.
    pub scheme: String,
    /// OpenDAL options. A value `$NAME` is read from the environment
    /// variable NAME at start, so secrets stay out of this file.
    pub options: BTreeMap<String, String>,
    /// Folder ids synced through this store.
    pub folders: Vec<String>,
    /// Run GC on this device (D18). Any number of devices may.
    #[serde(default)]
    pub gc: bool,
}

impl Config {
    /// Refuse a new folder at `location` if one syncs there already: its
    /// marker would go over the other's, and that one would stop syncing.
    pub fn check_free(&self, location: &Path) -> Result<()> {
        match self
            .folders
            .iter()
            .find(|f| places::same_place(&f.path, location))
        {
            None => Ok(()),
            Some(f) => Err(Error::Config(format!(
                "This folder already syncs here, as \"{}\". Choose another folder.",
                f.name
            ))),
        }
    }
}

impl CloudConf {
    /// The options with `$NAME` values read from the environment.
    pub fn resolved_options(&self) -> Result<Vec<(String, String)>> {
        self.options
            .iter()
            .map(|(k, v)| match v.strip_prefix('$') {
                Some(var) => std::env::var(var).map(|val| (k.clone(), val)).map_err(|_| {
                    Error::Config(format!(
                        "cloud {}: option {k} names ${var}, which is not set",
                        self.name
                    ))
                }),
                None => Ok((k.clone(), v.clone())),
            })
            .collect()
    }
}

impl FolderConf {
    pub fn folder_id(&self) -> Result<FolderId> {
        self.id
            .parse()
            .map_err(|_| Error::Config(format!("bad folder id {}", self.id)))
    }

    pub fn folder_key(&self) -> Result<FolderKey> {
        let b = hex_decode(&self.key)
            .and_then(|b| <[u8; 32]>::try_from(b).ok())
            .ok_or_else(|| Error::Config(format!("bad key for folder {}", self.name)))?;
        Ok(FolderKey(b))
    }
}

impl PeerConf {
    pub fn device_id(&self) -> Result<DeviceId> {
        self.id
            .parse()
            .map_err(|_| Error::Config(format!("bad peer id {}", self.id)))
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Paths inside one home folder.
#[derive(Debug, Clone)]
pub struct Home(pub PathBuf);

impl Home {
    pub fn key_path(&self) -> PathBuf {
        self.0.join("device.key")
    }

    pub fn config_path(&self) -> PathBuf {
        self.0.join("config.json")
    }

    pub fn index_path(&self, folder: &str) -> PathBuf {
        self.0.join("index").join(format!("{folder}.db"))
    }

    /// A cloud store's cache for one folder.
    pub fn cloud_cache_path(&self, store: &str, folder: &str) -> PathBuf {
        self.0.join("cloud").join(format!("{store}-{folder}.db"))
    }

    /// A cloud store's status for one folder; a subfolder, so folder
    /// status readers skip it.
    pub fn cloud_status_path(&self, store: &str, folder: &str) -> PathBuf {
        self.status_dir()
            .join("cloud")
            .join(format!("{folder}-{store}.json"))
    }

    pub fn status_dir(&self) -> PathBuf {
        self.0.join("status")
    }

    /// Move what this home kept of a folder it no longer syncs (its index,
    /// cloud caches and status) to `removed/<folder>-<time>/`, so joining
    /// the folder again starts fresh (D30). An old index lists every file
    /// it saw: a scan of a new, empty location would read them all as
    /// deleted and send the deletes on. Moved, not deleted, so its history
    /// stays on disk. Returns where it went, or None if nothing was left.
    pub fn set_aside(&self, folder: &str, at: i64) -> Result<Option<PathBuf>> {
        let index = self.index_path(folder);
        let mut found: Vec<PathBuf> = ["", "-wal", "-shm"]
            .iter()
            .map(|x| PathBuf::from(format!("{}{x}", index.display())))
            .collect();
        found.push(self.status_dir().join(format!("{folder}.json")));
        let tail = format!("-{folder}.db");
        if let Ok(entries) = fs::read_dir(self.0.join("cloud")) {
            for e in entries {
                let p = e?.path();
                if p.file_name()
                    .is_some_and(|n| n.to_string_lossy().ends_with(&tail))
                {
                    found.push(p);
                }
            }
        }
        found.retain(|p| p.exists());
        if found.is_empty() {
            return Ok(None);
        }
        let dest = self.0.join("removed").join(format!("{folder}-{at}"));
        fs::create_dir_all(&dest)?;
        for p in found {
            let name = p.file_name().expect("a file path has a name");
            fs::rename(&p, dest.join(name))?;
        }
        Ok(Some(dest))
    }

    pub fn key(&self) -> Result<DeviceKey> {
        let p = self.key_path();
        if !p.exists() {
            return Err(Error::Config(format!(
                "no device key at {}: run `syncmax init` first",
                p.display()
            )));
        }
        Ok(DeviceKey::load_or_create(&p)?)
    }

    /// Hold this from loading the config to saving it. The running daemon
    /// writes it too (D61), and the later save would drop the other's.
    pub fn writing(&self) -> MutexGuard<'static, ()> {
        static WRITING: Mutex<()> = Mutex::new(());
        WRITING.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn load(&self) -> Result<Config> {
        let p = self.config_path();
        let text =
            fs::read_to_string(&p).map_err(|e| Error::Config(format!("{}: {e}", p.display())))?;
        serde_json::from_str(&text).map_err(|e| Error::Config(format!("{}: {e}", p.display())))
    }

    /// Write the config atomically: a temp file, synced, then renamed over.
    pub fn save(&self, c: &Config) -> Result<()> {
        write_atomic(
            &self.config_path(),
            serde_json::to_string_pretty(c)
                .expect("config serializes")
                .as_bytes(),
        )
    }

    /// Hold the home's lock for as long as the returned file lives. The OS
    /// drops it if the process dies, so a crash leaves no stale lock.
    pub fn lock(&self) -> Result<fs::File> {
        fs::create_dir_all(&self.0)?;
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.0.join("daemon.lock"))?;
        match f.try_lock() {
            Ok(()) => Ok(f),
            Err(fs::TryLockError::WouldBlock) => Err(Error::Config(format!(
                "{} is in use by a running daemon or command",
                self.0.display()
            ))),
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        let b = [0u8, 1, 0xab, 0xff];
        assert_eq!(hex(&b), "0001abff");
        assert_eq!(hex_decode("0001abff").unwrap(), b);
        assert!(hex_decode("abc").is_none());
        assert!(hex_decode("zz").is_none());
    }
}
