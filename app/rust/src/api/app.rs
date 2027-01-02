//! What the Dart UI may call. Each call blocks a bridge worker thread, not
//! the UI thread. Numbers that cross the bridge are `i64` or `u32`, never
//! `u64` (D13: Dart sees `u64` as a boxed BigInt).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use flutter_rust_bridge::frb;
use syncmax_app::{App, Offer};

use crate::frb_generated::StreamSink;

/// The port a desktop listens on (fixed, so paired phones find it again).
#[frb(sync)]
pub fn default_port() -> u16 {
    syncmax_app::DEFAULT_PORT
}

/// The home folder a desktop uses when none is given: the same one the
/// `syncmax` command uses, so the two share one device identity.
#[frb(sync)]
pub fn default_home() -> String {
    syncmax_app::default_home().to_string_lossy().into_owned()
}

/// Where new folders go on a desktop (D26): `Documents/Syncmax`, or
/// `<home>/Syncmax` with a line for the user saying why.
pub struct DefaultParent {
    pub path: String,
    pub note: Option<String>,
}

/// This desktop's default parent folder. Not for Android: the app reaches
/// shared storage there only through the system picker.
#[frb(sync)]
pub fn default_parent() -> Result<DefaultParent> {
    let p = syncmax_app::default_parent()?;
    Ok(DefaultParent {
        path: p.path.to_string_lossy().into_owned(),
        note: p.note,
    })
}

/// Whether a pairing code shares a folder (true) or asks for one (false).
/// The system junk patterns the "Skip system files" switch covers (D28).
#[frb(sync)]
pub fn default_ignore_patterns() -> Vec<String> {
    syncmax_app::DEFAULT_PATTERNS
        .iter()
        .map(|p| p.to_string())
        .collect()
}

#[frb(sync)]
pub fn code_gives(code: String) -> Result<bool> {
    Ok(syncmax_app::code_gives(&code)?)
}

pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub listens: bool,
    /// The port a desktop listens on; 0 for a phone.
    pub port: u16,
}

/// Light or dark, or as the system says (G3).
pub enum AppTheme {
    System,
    Light,
    Dark,
}

/// The app's own settings on this device, not any folder's.
pub struct AppSettings {
    pub theme: AppTheme,
    /// Closing the window keeps syncing in the tray; off, it quits.
    pub close_to_tray: bool,
    /// Ask GitHub once a day whether a newer version is out (G9).
    pub check_updates: bool,
    /// When GitHub last answered, in ms since 1970; 0 for never.
    pub update_checked_ms: i64,
    /// The newer version the last check found, such as `0.3.0`.
    pub update_found: Option<String>,
    /// The version the user does not want to hear about.
    pub update_skipped: Option<String>,
    /// Which news makes a notification (G5).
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

/// What `read_file` read; `cut` if the file is longer.
pub struct FileBytes {
    pub bytes: Vec<u8>,
    pub cut: bool,
}

/// The order of the files in a files list (D39).
#[derive(Clone, Copy)]
pub enum FileSort {
    Name,
    Newest,
    Largest,
    Type,
}

impl From<syncmax_app::FileSort> for FileSort {
    fn from(s: syncmax_app::FileSort) -> Self {
        match s {
            syncmax_app::FileSort::Name => Self::Name,
            syncmax_app::FileSort::Newest => Self::Newest,
            syncmax_app::FileSort::Largest => Self::Largest,
            syncmax_app::FileSort::Type => Self::Type,
        }
    }
}

impl From<FileSort> for syncmax_app::FileSort {
    fn from(s: FileSort) -> Self {
        match s {
            FileSort::Name => Self::Name,
            FileSort::Newest => Self::Newest,
            FileSort::Largest => Self::Largest,
            FileSort::Type => Self::Type,
        }
    }
}

/// Whether Syncmax starts when the user signs in to Windows (G4).
pub struct StartupInfo {
    pub enabled: bool,
    /// It starts in the notification area, with no window.
    pub minimised: bool,
}

/// Read Start with Windows from the user's Run key. Windows only.
pub fn start_with_windows() -> Result<StartupInfo> {
    let s = syncmax_app::startup_at(syncmax_app::RUN_KEY)?;
    Ok(StartupInfo {
        enabled: s.on,
        minimised: s.minimised,
    })
}

/// Turn Start with Windows on for this app's own exe, or off.
pub fn set_start_with_windows(enabled: bool, minimised: bool) -> Result<()> {
    let exe = std::env::current_exe()?;
    Ok(syncmax_app::set_startup_at(
        syncmax_app::RUN_KEY,
        &exe,
        syncmax_app::Startup {
            on: enabled,
            minimised,
        },
    )?)
}

/// News for a notification (G5). A later one with the same tag replaces it.
pub struct NoticeInfo {
    pub tag: String,
    pub title: String,
    pub text: String,
}

/// Where a click on a Windows notification goes: the tag of the notice.
static CLICKS: Mutex<Option<StreamSink<String>>> = Mutex::new(None);

/// The tags of clicked Windows notifications, while the app runs.
pub fn notice_clicks(sink: StreamSink<String>) {
    *CLICKS.lock().expect("clicks lock") = Some(sink);
}

/// The thumbnail Windows has for a file, as an encoded image about `px`
/// wide or high; None if it has only an icon (D39).
pub fn file_thumbnail(path: String, px: u32) -> Result<Option<Vec<u8>>> {
    Ok(syncmax_app::thumbnail(path.as_ref(), px)?)
}

/// Show a Windows notification.
pub fn show_notice(notice: NoticeInfo) -> Result<()> {
    let exe = std::env::current_exe()?;
    let icon = exe
        .parent()
        .ok_or_else(|| anyhow::anyhow!("{} has no folder", exe.display()))?
        .join("data/flutter_assets/icon/icon-256.png");
    let tag = notice.tag.clone();
    Ok(syncmax_app::show_toast(
        &notice.title,
        &notice.text,
        &notice.tag,
        // Windows wants one kind of separator in the registered path.
        &icon.components().collect::<PathBuf>(),
        move || {
            if let Some(sink) = CLICKS.lock().expect("clicks lock").as_ref() {
                // An error means the Dart side is gone, so nobody listens.
                let _ = sink.add(tag.clone());
            }
        },
    )?)
}

pub struct PeerInfo {
    pub id: String,
    pub last_seen_ms: i64,
    pub name: String,
    pub connected: bool,
    pub caught_up: bool,
}

pub enum SyncDirection {
    TwoWay,
    SendOnly,
    ReceiveOnly,
}

/// When a folder syncs on this device (D29). Each rule makes it wait.
pub struct FolderRules {
    /// Wait while on mobile data; a metered Wi-Fi is allowed.
    pub no_mobile_data: bool,
    /// Wait while the connection is metered.
    pub no_metered: bool,
    /// Wait while on battery.
    pub only_charging: bool,
}

/// Why a folder waits (D29), in the order the card names them.
pub enum WaitReason {
    /// The OS has not reported the network and power state yet.
    Checking,
    Wifi,
    Unmetered,
    Charging,
}

pub struct FolderInfo {
    /// Network and power rules on this device (D29).
    pub rules: FolderRules,
    /// What the rules wait for now; empty when the folder may sync.
    pub waiting: Vec<WaitReason>,
    pub direction: SyncDirection,
    pub keep_deleted: bool,
    pub not_applied: i64,
    pub not_sent: i64,
    /// What this device leaves out (D28), in gitignore syntax.
    pub ignore_patterns: Vec<String>,
    /// The system junk patterns are on.
    pub ignore_defaults: bool,
    /// Items the last scan left out; a directory counts once.
    pub ignored: i64,
    /// Changes from other devices to ignored paths, not applied.
    pub ignored_incoming: i64,
    /// Days this device keeps history (D31); None keeps it until the
    /// size limit or the user empties it.
    pub history_keep_days: Option<u32>,
    /// Most bytes of history here; None has no limit.
    pub history_max_bytes: Option<i64>,
    /// Versions kept here now, and their bytes.
    pub history_versions: i64,
    pub history_bytes: i64,
    pub id: String,
    pub name: String,
    pub location: String,
    /// Differs from the last look when anything in here does (D50); only
    /// good for comparing.
    pub mark: i64,
    /// Changes whenever a file here comes, goes or changes (D45); only
    /// good for comparing.
    pub state: String,
    pub has_status: bool,
    pub idle: bool,
    pub needs: i64,
    pub in_flight: u32,
    pub held: Vec<String>,
    pub guard_waiting: Option<i64>,
    pub stopped: Option<String>,
    pub last_error: Option<String>,
    /// Milliseconds since 1970; 0 if the daemon never wrote status.
    pub updated_ms: i64,
    /// Open conflicts, as of the last status.
    pub conflicts: u32,
    pub peers: Vec<PeerInfo>,
    /// Auto sync is off on this device (D25).
    pub paused: bool,
    /// A "sync now" runs on this paused folder.
    pub syncing_once: bool,
}

/// One kept version of a file (history).
pub struct VersionInfo {
    /// The id to restore it by.
    pub id: i64,
    /// The path it had, folder-relative with `/`.
    pub path: String,
    pub size: i64,
    /// When it was last changed, milliseconds since 1970.
    pub modified_ms: i64,
    /// When it was kept, milliseconds since 1970.
    pub kept_ms: i64,
    /// "replaced", "deleted", "conflict resolved", ...
    pub reason: String,
    /// The device that made this version.
    pub device: String,
}

/// One line of a folder's log (D60).
pub struct ActivityInfo {
    pub id: i64,
    /// When this device recorded it, milliseconds since 1970.
    pub at_ms: i64,
    /// "added", "changed", "moved", "deleted" or "restored" for a file. For
    /// a device: "paired", "joined" if it paired with another one (D61),
    /// "removed", or "left" if `device` took this one out (D62).
    pub action: String,
    /// Folder-relative with `/`; empty for a pairing.
    pub path: String,
    /// Where a moved file was before; who removed a device.
    pub from: Option<String>,
    pub is_dir: bool,
    /// The device that did it, or that was paired.
    pub device: String,
    /// This device did it.
    pub here: bool,
}

/// One side of a conflict.
pub struct SideInfo {
    pub device: String,
    pub size: i64,
    pub modified_ms: i64,
}

/// An open conflict: two devices changed `path` at once (rule 4).
pub struct ConflictInfo {
    pub path: String,
    /// Where the other side was kept.
    pub copy_path: String,
    pub copy: SideInfo,
    /// What is at the path now; None if it was deleted since.
    pub current: Option<SideInfo>,
}

/// Changes held back until the user lets them through (rule 5).
pub struct HeldChanges {
    /// Files that would be deleted here.
    pub deletes: i64,
    /// Files whose content would be replaced here.
    pub edits: i64,
    /// The first of them, deletes first.
    pub files: Vec<HeldFile>,
}

pub struct HeldFile {
    /// Folder-relative, with `/`.
    pub path: String,
    pub deleted: bool,
}

/// How many held files the app lists; the counts cover them all.
const HELD_LISTED: u32 = 500;

/// A file or subdirectory in a folder's files list (D24).
pub struct FileInfo {
    pub name: String,
    /// Folder-relative, with `/`.
    pub path: String,
    pub is_dir: bool,
    /// A directory without a file in it (D57).
    pub empty: bool,
    /// Zero for a directory.
    pub size: i64,
    /// When it was last changed, milliseconds since 1970; 0 for a directory.
    pub modified_ms: i64,
    /// The bytes are on this device. False for a new file on its way here
    /// (D45), and for one removed from this device.
    pub local: bool,
    /// The user removed it from this device only (D47). For a directory:
    /// something in it was.
    pub removed: bool,
    /// How much of the version on its way is here, in percent; None while
    /// it is not being fetched.
    pub percent: Option<u8>,
    /// The device that made this version; None for a directory.
    pub made_on: Option<String>,
    pub made_here: bool,
    pub not_sent: bool,
    /// A different version from this device waits to be applied here.
    pub incoming_from: Option<String>,
    /// That waiting version deletes the file.
    pub incoming_deleted: bool,
}

/// What removing files from this device did (D47).
pub struct RemovedInfo {
    pub files: u32,
    /// Files that stayed here, each with why.
    pub refused: Vec<RefusedFile>,
}

/// What moving items did (D52).
pub struct MovedInfo {
    /// Where the items that moved are now: a taken name got a number (D58).
    pub moved: Vec<String>,
    /// Items that stayed where they were, each with why.
    pub refused: Vec<RefusedFile>,
}

pub struct RefusedFile {
    pub path: String,
    pub why: String,
}

/// A page of a files list; pass `next` back for the page after (None: the
/// list is complete).
pub struct FileListing {
    pub items: Vec<FileInfo>,
    pub next: Option<String>,
}

/// A subdirectory in the folder tree (D55).
pub struct DirInfo {
    pub name: String,
    /// Folder-relative, with `/`.
    pub path: String,
    /// It has subdirectories of its own.
    pub has_dirs: bool,
}

/// A file the user picked to add to a folder (D34): a path on a PC, or on
/// Android a file descriptor the host opened from the picker, which this
/// call then owns and closes.
pub struct PickedFile {
    pub name: String,
    pub path: Option<String>,
    pub fd: Option<i32>,
}

/// A file that was added. `ignored`: it matches the folder's ignore
/// patterns, so it stays on this device.
pub struct AddedFile {
    pub path: String,
    pub ignored: bool,
}

fn added(files: Vec<syncmax_app::Added>) -> Vec<AddedFile> {
    files
        .into_iter()
        .map(|a| AddedFile {
            path: a.path,
            ignored: a.ignored,
        })
        .collect()
}

/// Turn a picked file into an open file. Every fd is taken over before
/// anything can fail, so an error still closes them all.
fn open_picked(p: PickedFile) -> Result<syncmax_app::Source> {
    let file = match (p.fd, p.path) {
        #[cfg(unix)]
        (Some(fd), _) => {
            use std::os::fd::FromRawFd;
            // SAFETY: the host detached this fd for this call; nothing else
            // owns or closes it.
            unsafe { std::fs::File::from_raw_fd(fd) }
        }
        (None, Some(path)) => {
            std::fs::File::open(&path).map_err(|e| anyhow::anyhow!("Could not open {path}: {e}"))?
        }
        _ => anyhow::bail!("{}: no file to read", p.name),
    };
    Ok(syncmax_app::Source { name: p.name, file })
}

/// Which side of a conflict to keep.
pub enum KeepSide {
    /// The file at the path; the copy goes to history.
    Current,
    /// The copy, moved into the path; the other goes to history.
    Copy,
    /// Both; the copy gets a plain name next to the original.
    Both,
}

pub struct PairResult {
    pub peer_name: String,
    pub folder_name: String,
}

pub struct SyncResult {
    pub synced: bool,
    pub reason: String,
    pub seconds: f64,
}

/// One open home. Dart holds it for the app's lifetime; on Android a
/// background job may use the same one (`crate::shared`).
#[frb(opaque)]
pub struct SyncmaxApp(Arc<App>);

/// Open (and lock) the home at `home`, or share the one already open in
/// this process.
pub fn open_app(home: String) -> Result<SyncmaxApp> {
    let app = crate::shared::app(&PathBuf::from(home))?;
    // The Windows app reads network cost and power itself; Android's
    // Kotlin side pushes them over JNI (D29).
    // A failed read leaves folders with rules waiting, and their cards say
    // "Checking network and power"; the app still opens.
    #[cfg(windows)]
    if let Err(e) = app.follow_system() {
        syncmax_types::log!("cannot follow the network and power state", "{e}");
    }
    Ok(SyncmaxApp(app))
}

#[frb(ignore)]
pub(crate) fn opener() -> Arc<dyn syncmax_app::Opener> {
    #[cfg(target_os = "android")]
    return Arc::new(crate::android::opener::AndroidOpener);
    #[cfg(not(target_os = "android"))]
    Arc::new(syncmax_app::StdOpener)
}

impl SyncmaxApp {
    /// This build's version, such as `0.2.6`. The workspace version; a
    /// release bumps it together with the pubspec's (HANDBOOK, Release).
    #[frb(sync)]
    pub fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }

    #[frb(sync)]
    pub fn is_set_up(&self) -> bool {
        self.0.is_set_up()
    }

    /// Set the device up. `port` makes a desktop that listens on all
    /// interfaces at that port; None makes a phone, which only dials.
    pub fn set_up(&self, name: String, port: Option<u16>) -> Result<DeviceInfo> {
        let listen = port.map(|p| SocketAddr::from(([0, 0, 0, 0], p)));
        Ok(device(self.0.set_up(&name, listen)?))
    }

    pub fn device(&self) -> Result<DeviceInfo> {
        Ok(device(self.0.device()?))
    }

    pub fn start(&self) -> Result<()> {
        Ok(self.0.start()?)
    }

    /// Change this device's name (G1). Paired devices keep the name they
    /// know; new pairings learn this one.
    pub fn rename_device(&self, name: String) -> Result<DeviceInfo> {
        self.0.rename_device(&name)?;
        Ok(device(self.0.device()?))
    }

    /// The app's settings; the defaults if none were saved. Readable
    /// before setup.
    pub fn app_settings(&self) -> Result<AppSettings> {
        Ok(settings_info(self.0.app_settings()?))
    }

    pub fn set_app_settings(&self, settings: AppSettings) -> Result<()> {
        Ok(self.0.set_app_settings(&settings_from(settings))?)
    }

    /// The news since the last call, of the kinds Settings has on (G5).
    pub fn new_notices(&self) -> Result<Vec<NoticeInfo>> {
        let news = self.0.new_notices()?.into_iter();
        Ok(news
            .map(|n| NoticeInfo {
                tag: n.tag,
                title: n.title,
                text: n.text,
            })
            .collect())
    }

    /// The diagnostic report (G10); `os` is the system's version text.
    pub fn diagnostics(&self, os: String) -> Result<String> {
        Ok(self.0.diagnostics(&self.version(), &os)?)
    }

    /// The home folder; the log is in its `logs` folder (G10).
    #[frb(sync)]
    pub fn home_dir(&self) -> String {
        self.0.home().to_string_lossy().into_owned()
    }

    /// Stop syncing every folder here; files stay (G15). Returns how
    /// many folders this device left.
    pub fn leave_all_folders(&self) -> Result<u32> {
        Ok(self.0.leave_all_folders()? as u32)
    }

    /// Erase this device's Syncmax data: key, config, indexes, settings
    /// (G15). Files in folders stay. The device must be set up again.
    pub fn erase_device(&self) -> Result<()> {
        Ok(self.0.erase_device()?)
    }

    pub fn stop(&self) -> Result<bool> {
        Ok(self.0.stop()?)
    }

    #[frb(sync)]
    pub fn is_running(&self) -> bool {
        self.0.is_running()
    }

    pub fn add_folder(&self, location: String, name: Option<String>) -> Result<FolderInfo> {
        Ok(folder(self.0.add_folder(&location, name.as_deref())?))
    }

    /// Start syncing a new folder `name` at `parent/name`, made if missing.
    pub fn add_folder_in(&self, parent: String, name: String) -> Result<FolderInfo> {
        Ok(folder(self.0.add_folder_in(parent.as_ref(), &name)?))
    }

    pub fn rename_folder(&self, folder_id: String, name: String) -> Result<()> {
        Ok(self.0.rename_folder(&folder_id, &name)?)
    }

    pub fn remove_folder(&self, folder_id: String) -> Result<()> {
        Ok(self.0.remove_folder(&folder_id)?)
    }

    /// Take a device out of a folder, on every device in it (D62). It
    /// keeps its files.
    pub fn remove_device(&self, folder_id: String, device_id: String) -> Result<()> {
        Ok(self.0.remove_device(&folder_id, &device_id)?)
    }

    pub fn folders(&self) -> Result<Vec<FolderInfo>> {
        Ok(self.0.folders()?.into_iter().map(folder).collect())
    }

    /// Show a code that shares `folder` (by name; None if there is one).
    pub fn pair_show_give(&self, folder: Option<String>) -> Result<String> {
        Ok(self.0.pair_show(Offer::Give(folder), None)?)
    }

    /// Show a code that asks the other device for a folder, kept at
    /// `location`.
    pub fn pair_show_take(&self, location: String) -> Result<String> {
        Ok(self.0.pair_show(Offer::Take(location.into()), None)?)
    }

    /// Show a code that asks the other device for a folder, kept in a new
    /// folder under `parent`, named after it (D26).
    pub fn pair_show_take_into(&self, parent: String) -> Result<String> {
        Ok(self.0.pair_show(Offer::TakeInto(parent.into()), None)?)
    }

    /// Wait for the other device to use the shown code.
    pub fn pair_wait(&self, timeout_secs: u32) -> Result<PairResult> {
        let o = self.0.pair_wait(Duration::from_secs(timeout_secs.into()))?;
        Ok(pair_result(o))
    }

    #[frb(sync)]
    pub fn pair_cancel(&self) {
        self.0.pair_cancel()
    }

    /// Join with a code that shares a folder; keep it at `location`.
    pub fn pair_join_take(&self, code: String, location: String) -> Result<PairResult> {
        Ok(pair_result(
            self.0.pair_join(&code, Offer::Take(location.into()))?,
        ))
    }

    /// Join with a code that shares a folder; keep it in a new folder
    /// under `parent`, named after the shared folder (D26).
    pub fn pair_join_take_into(&self, code: String, parent: String) -> Result<PairResult> {
        Ok(pair_result(
            self.0.pair_join(&code, Offer::TakeInto(parent.into()))?,
        ))
    }

    /// Join with a code that asks for a folder; share `folder`.
    pub fn pair_join_give(&self, code: String, folder: Option<String>) -> Result<PairResult> {
        Ok(pair_result(self.0.pair_join(&code, Offer::Give(folder))?))
    }

    /// What happened in a folder, newest first (D60): all of it, only to
    /// the file at `path`, or only where `find` is in a path.
    pub fn activity(
        &self,
        folder_id: String,
        path: Option<String>,
        find: Option<String>,
        limit: u32,
    ) -> Result<Vec<ActivityInfo>> {
        let q = syncmax_app::ActivityQuery { path, find, limit };
        let rows = self.0.activity(&folder_id, q)?;
        Ok(rows
            .into_iter()
            .map(|a| ActivityInfo {
                id: a.id,
                at_ms: a.at_ms,
                action: a.action,
                path: a.path,
                from: a.from,
                is_dir: a.dir,
                device: a.device,
                here: a.here,
            })
            .collect())
    }

    /// A folder's kept versions, newest first.
    pub fn history(&self, folder_id: String) -> Result<Vec<VersionInfo>> {
        Ok(self
            .0
            .history(&folder_id)?
            .into_iter()
            .map(|v| VersionInfo {
                id: v.id,
                path: v.path,
                size: v.size as i64,
                modified_ms: v.mtime / 1_000_000,
                kept_ms: v.kept_at / 1_000_000,
                reason: v.reason,
                device: v.device,
            })
            .collect())
    }

    /// Put a kept version back at its path; a file there goes to history
    /// first. Returns the path.
    pub fn restore(&self, folder_id: String, id: i64) -> Result<String> {
        Ok(self.0.restore(&folder_id, id)?)
    }

    pub fn conflicts(&self, folder_id: String) -> Result<Vec<ConflictInfo>> {
        Ok(self
            .0
            .conflicts(&folder_id)?
            .into_iter()
            .map(|c| ConflictInfo {
                path: c.path,
                copy_path: c.copy_path,
                copy: side(c.copy),
                current: c.current.map(side),
            })
            .collect())
    }

    pub fn resolve(&self, folder_id: String, copy_path: String, keep: KeepSide) -> Result<()> {
        let keep = match keep {
            KeepSide::Current => syncmax_app::Keep::Current,
            KeepSide::Copy => syncmax_app::Keep::Copy,
            KeepSide::Both => syncmax_app::Keep::Both,
        };
        Ok(self.0.resolve(&folder_id, &copy_path, keep)?)
    }

    /// What waits for the user's yes in a folder, or None.
    pub fn held_changes(&self, folder_id: String) -> Result<Option<HeldChanges>> {
        Ok(self
            .0
            .guarded(&folder_id, HELD_LISTED)?
            .map(|g| HeldChanges {
                deletes: g.deletes as i64,
                edits: g.edits as i64,
                files: g
                    .files
                    .into_iter()
                    .map(|(path, deleted)| HeldFile { path, deleted })
                    .collect(),
            }))
    }

    /// Let the `seen` held changes the user was shown go ahead. False if
    /// nothing waits any more.
    pub fn approve_held(&self, folder_id: String, seen: i64) -> Result<bool> {
        Ok(self.0.approve(&folder_id, seen.max(0) as u64)?)
    }

    /// Up to `limit` items of directory `dir` ("" for the top) in a folder,
    /// subdirectories first, from the index. With words in `search`, the
    /// files at any depth under `dir` that have them all in their path.
    /// `cursor` is the last page's `next`, or None for the first page.
    pub fn list_files(
        &self,
        folder_id: String,
        dir: String,
        sort: FileSort,
        search: String,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<FileListing> {
        let query = syncmax_app::FileQuery {
            sort: sort.into(),
            search,
        };
        let p = self
            .0
            .list_files(&folder_id, &dir, &query, cursor.as_deref(), limit as usize)?;
        Ok(FileListing {
            items: p.items.into_iter().map(file_info).collect(),
            next: p.next,
        })
    }

    /// The subdirectories of each of `dirs`, for the folder tree (D55).
    /// Empty for one that is not there.
    pub fn list_dirs(&self, folder_id: String, dirs: Vec<String>) -> Result<Vec<Vec<DirInfo>>> {
        let all = self.0.list_dirs(&folder_id, &dirs)?;
        Ok(all
            .into_iter()
            .map(|level| {
                level
                    .into_iter()
                    .map(|d| DirInfo {
                        name: d.name,
                        path: d.path,
                        has_dirs: d.has_dirs,
                    })
                    .collect()
            })
            .collect())
    }

    /// Delete files, or directories with everything in them, on every
    /// device (D47). Each keeps a copy in its history. Returns how many
    /// files that were.
    pub fn delete_files(&self, folder_id: String, paths: Vec<String>) -> Result<u32> {
        Ok(self.0.delete_files(&folder_id, &paths)? as u32)
    }

    /// Remove files from this device only (D47). Waits until another
    /// device says that it has them.
    pub fn remove_here(&self, folder_id: String, paths: Vec<String>) -> Result<RemovedInfo> {
        let r = self.0.remove_here(&folder_id, &paths)?;
        Ok(RemovedInfo {
            files: r.files as u32,
            refused: refused(r.refused),
        })
    }

    /// Give a file or directory another name in the same directory (D52).
    /// Returns its new path, with a number if the name was taken (D58).
    pub fn rename_item(&self, folder_id: String, path: String, name: String) -> Result<String> {
        Ok(self.0.rename_item(&folder_id, &path, &name)?)
    }

    /// Move files and directories into `dir` ("" for the top) of the same
    /// folder (D52).
    pub fn move_items(
        &self,
        folder_id: String,
        paths: Vec<String>,
        dir: String,
    ) -> Result<MovedInfo> {
        let m = self.0.move_items(&folder_id, &paths, &dir)?;
        Ok(MovedInfo {
            moved: m.moved,
            refused: refused(m.refused),
        })
    }

    /// Make a directory in `dir` ("" for the top); returns its path (D52).
    /// The path has a number if the name was taken (D58).
    pub fn make_dir(&self, folder_id: String, dir: String, name: String) -> Result<String> {
        Ok(self.0.make_dir(&folder_id, &dir, &name)?)
    }

    /// Fetch files removed from this device again (D47). Returns how many
    /// are on their way.
    pub fn download_here(&self, folder_id: String, paths: Vec<String>) -> Result<u32> {
        Ok(self.0.download_here(&folder_id, &paths)? as u32)
    }

    /// The first `limit` bytes of a file, to show it in the app (D40).
    pub fn read_file(&self, folder_id: String, path: String, limit: u32) -> Result<FileBytes> {
        let f = self.0.read_file(&folder_id, &path, limit.into())?;
        Ok(FileBytes {
            bytes: f.bytes,
            cut: f.cut,
        })
    }

    /// Copy picked files into directory `dir` ("" for the top) of a folder
    /// (D34). A taken name gets a number; nothing is replaced.
    pub fn add_files(
        &self,
        folder_id: String,
        dir: String,
        files: Vec<PickedFile>,
    ) -> Result<Vec<AddedFile>> {
        // Open them all first (collect does not stop early in map), so
        // every fd is owned before the first error returns.
        let opened: Vec<Result<syncmax_app::Source>> = files.into_iter().map(open_picked).collect();
        let sources = opened.into_iter().collect::<Result<Vec<_>>>()?;
        Ok(added(self.0.add_files(&folder_id, &dir, sources)?))
    }

    /// Copy files and whole directories dropped on the app into `dir` (""
    /// for the top) of a folder (D46), by the rules of `add_files`.
    pub fn add_paths(
        &self,
        folder_id: String,
        dir: String,
        paths: Vec<String>,
    ) -> Result<Vec<AddedFile>> {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        Ok(added(self.0.add_paths(&folder_id, &dir, &paths)?))
    }

    pub fn sync_once(&self, budget_secs: u32, connect_secs: u32) -> Result<SyncResult> {
        let r = self.0.sync_once(
            Duration::from_secs(budget_secs.into()),
            Duration::from_secs(connect_secs.into()),
        )?;
        Ok(sync_result(r))
    }

    pub fn set_direction(
        &self,
        folder_id: String,
        direction: SyncDirection,
        keep_deleted: bool,
    ) -> Result<()> {
        use syncmax_app::Direction;
        let mode = match direction {
            SyncDirection::TwoWay => Direction::TwoWay,
            SyncDirection::SendOnly => Direction::SendOnly,
            SyncDirection::ReceiveOnly => Direction::ReceiveOnly { keep_deleted },
        };
        Ok(self.0.set_direction(&folder_id, mode)?)
    }

    /// Change what this device leaves out of a folder (D28). An invalid
    /// pattern is refused with its text.
    pub fn set_ignores(
        &self,
        folder_id: String,
        patterns: Vec<String>,
        defaults: bool,
    ) -> Result<()> {
        let s = syncmax_app::IgnoreSettings { patterns, defaults };
        Ok(self.0.set_ignores(&folder_id, s)?)
    }

    /// Change how much history this device keeps for a folder (D31) and
    /// prune to it now. Returns how many kept versions went.
    pub fn set_history_settings(
        &self,
        folder_id: String,
        keep_days: Option<u32>,
        max_bytes: Option<i64>,
    ) -> Result<i64> {
        let max_bytes = max_bytes
            .map(|b| {
                u64::try_from(b).map_err(|_| anyhow::anyhow!("A size limit must be above zero."))
            })
            .transpose()?;
        let s = syncmax_app::HistorySettings {
            keep_days,
            max_bytes,
        };
        Ok(self.0.set_history_settings(&folder_id, s)? as i64)
    }

    /// Remove every kept version of a folder on this device; the files in
    /// the folder stay. Returns how many went.
    pub fn empty_history(&self, folder_id: String) -> Result<i64> {
        Ok(self.0.empty_history(&folder_id)? as i64)
    }

    pub fn push_mine(&self, folder_id: String) -> Result<()> {
        Ok(self.0.push_mine(&folder_id)?)
    }

    pub fn undo_local(&self, folder_id: String) -> Result<()> {
        Ok(self.0.undo_local(&folder_id)?)
    }

    /// Turn auto sync off (`paused`) or back on for a folder (D25).
    pub fn set_paused(&self, folder_id: String, paused: bool) -> Result<()> {
        Ok(self.0.set_paused(&folder_id, paused)?)
    }

    /// Pause or resume every folder.
    pub fn set_all_paused(&self, paused: bool) -> Result<()> {
        Ok(self.0.set_all_paused(paused)?)
    }

    /// Set a folder's network and power rules on this device (D29).
    pub fn set_rules(&self, folder_id: String, rules: FolderRules) -> Result<()> {
        Ok(self.0.set_rules(&folder_id, rules_from(rules))?)
    }

    /// What the background job may wait for: the rules every live,
    /// shared folder has (WorkManager constraints).
    pub fn background_rules(&self) -> Result<FolderRules> {
        Ok(rules_info(self.0.background_rules()?))
    }

    /// Sync one folder until it settles; a paused folder stays paused.
    pub fn sync_folder_now(
        &self,
        folder_id: String,
        budget_secs: u32,
        connect_secs: u32,
    ) -> Result<SyncResult> {
        let r = self.0.sync_folder_now(
            &folder_id,
            Duration::from_secs(budget_secs.into()),
            Duration::from_secs(connect_secs.into()),
        )?;
        Ok(sync_result(r))
    }
}

fn rules_info(r: syncmax_app::Rules) -> FolderRules {
    FolderRules {
        no_mobile_data: r.no_mobile_data,
        no_metered: r.no_metered,
        only_charging: r.only_charging,
    }
}

fn rules_from(r: FolderRules) -> syncmax_app::Rules {
    syncmax_app::Rules {
        no_mobile_data: r.no_mobile_data,
        no_metered: r.no_metered,
        only_charging: r.only_charging,
    }
}

fn sync_result(r: syncmax_app::SyncReport) -> SyncResult {
    SyncResult {
        synced: r.synced,
        reason: r.reason,
        seconds: r.seconds,
    }
}

fn device(d: syncmax_app::DeviceInfo) -> DeviceInfo {
    DeviceInfo {
        id: d.id,
        name: d.name,
        listens: d.listens,
        port: d.port,
    }
}

fn settings_info(s: syncmax_app::AppSettings) -> AppSettings {
    AppSettings {
        theme: match s.theme {
            syncmax_app::Theme::System => AppTheme::System,
            syncmax_app::Theme::Light => AppTheme::Light,
            syncmax_app::Theme::Dark => AppTheme::Dark,
        },
        close_to_tray: s.close_to_tray,
        check_updates: s.check_updates,
        update_checked_ms: s.update_checked_ms,
        update_found: s.update_found,
        update_skipped: s.update_skipped,
        notify_conflicts: s.notify_conflicts,
        notify_stopped: s.notify_stopped,
        notify_approval: s.notify_approval,
        notify_first_sync: s.notify_first_sync,
        notify_asked: s.notify_asked,
        files_sort: s.files_sort.into(),
        files_grid: s.files_grid,
    }
}

fn settings_from(s: AppSettings) -> syncmax_app::AppSettings {
    syncmax_app::AppSettings {
        theme: match s.theme {
            AppTheme::System => syncmax_app::Theme::System,
            AppTheme::Light => syncmax_app::Theme::Light,
            AppTheme::Dark => syncmax_app::Theme::Dark,
        },
        close_to_tray: s.close_to_tray,
        check_updates: s.check_updates,
        update_checked_ms: s.update_checked_ms,
        update_found: s.update_found,
        update_skipped: s.update_skipped,
        notify_conflicts: s.notify_conflicts,
        notify_stopped: s.notify_stopped,
        notify_approval: s.notify_approval,
        notify_first_sync: s.notify_first_sync,
        notify_asked: s.notify_asked,
        files_sort: s.files_sort.into(),
        files_grid: s.files_grid,
    }
}

fn pair_result(o: syncmax_app::Outcome) -> PairResult {
    PairResult {
        peer_name: o.peer_name,
        folder_name: o.folder_name,
    }
}

fn refused(files: Vec<(String, String)>) -> Vec<RefusedFile> {
    files
        .into_iter()
        .map(|(path, why)| RefusedFile { path, why })
        .collect()
}

fn file_info(f: syncmax_app::FileItem) -> FileInfo {
    FileInfo {
        name: f.name,
        path: f.path,
        is_dir: f.is_dir,
        empty: f.empty,
        size: f.size as i64,
        modified_ms: f.mtime / 1_000_000,
        local: f.local,
        removed: f.removed,
        percent: f.percent,
        made_on: f.made_on,
        made_here: f.made_here,
        not_sent: f.not_sent,
        incoming_from: f.incoming_from,
        incoming_deleted: f.incoming_deleted,
    }
}

fn side(s: syncmax_app::SideView) -> SideInfo {
    SideInfo {
        device: s.device,
        size: s.size as i64,
        modified_ms: s.mtime / 1_000_000,
    }
}

fn folder(f: syncmax_app::FolderView) -> FolderInfo {
    use syncmax_app::Direction;
    let mark = f.mark() as i64;
    let (direction, keep_deleted) = match f.direction {
        Direction::TwoWay => (SyncDirection::TwoWay, false),
        Direction::SendOnly => (SyncDirection::SendOnly, false),
        Direction::ReceiveOnly { keep_deleted } => (SyncDirection::ReceiveOnly, keep_deleted),
    };
    FolderInfo {
        mark,
        rules: rules_info(f.rules),
        waiting: f
            .waiting
            .into_iter()
            .map(|w| match w {
                syncmax_app::Wait::Checking => WaitReason::Checking,
                syncmax_app::Wait::Wifi => WaitReason::Wifi,
                syncmax_app::Wait::Unmetered => WaitReason::Unmetered,
                syncmax_app::Wait::Charging => WaitReason::Charging,
            })
            .collect(),
        direction,
        keep_deleted,
        not_applied: f.not_applied as i64,
        not_sent: f.not_sent as i64,
        ignore_patterns: f.ignore.patterns,
        ignore_defaults: f.ignore.defaults,
        ignored: f.ignored as i64,
        ignored_incoming: f.ignored_incoming as i64,
        history_keep_days: f.history.keep_days,
        history_max_bytes: f.history.max_bytes.map(|b| b as i64),
        history_versions: f.history_versions as i64,
        history_bytes: f.history_bytes as i64,
        id: f.id,
        name: f.name,
        location: f.location,
        state: f.state,
        has_status: f.has_status,
        idle: f.idle,
        needs: f.needs as i64,
        in_flight: f.in_flight,
        held: f.held,
        guard_waiting: f.guard_waiting.map(|n| n as i64),
        stopped: f.stopped,
        last_error: f.last_error,
        updated_ms: f.updated_at / 1_000_000,
        conflicts: f.conflicts as u32,
        peers: f
            .peers
            .into_iter()
            .map(|p| PeerInfo {
                id: p.id,
                last_seen_ms: p.last_seen / 1_000_000,
                name: p.name,
                connected: p.connected,
                caught_up: p.caught_up,
            })
            .collect(),
        paused: f.paused,
        syncing_once: f.syncing_once,
    }
}
