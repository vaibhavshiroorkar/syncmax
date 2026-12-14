//! How the daemon reaches a folder's files. A folder's location is a path
//! on the desktop; on Android it is a SAF tree URI, which only the app's
//! opener understands. The daemon itself does not care which.

use std::io;
use std::path::{Path, PathBuf};

use syncmax_fs::{Fs, StdFs};

/// One folder, opened.
pub struct Opened {
    pub fs: Box<dyn Fs + Send>,
    /// A local directory to watch for changes; None means rely on rescans.
    pub watch: Option<PathBuf>,
    /// Hold back names Windows cannot store (rule 7). True on Windows and
    /// for Android shared storage, which refuses the same characters (A).
    pub windows_names: bool,
}

pub trait Opener: Send + Sync {
    /// Open the folder at `location`. The folder may not exist yet: the
    /// engine writes its marker, which creates the root.
    fn open(&self, location: &Path) -> io::Result<Opened>;
}

/// Plain directories through `std::fs`.
pub struct StdOpener;

impl Opener for StdOpener {
    fn open(&self, location: &Path) -> io::Result<Opened> {
        Ok(Opened {
            fs: Box::new(StdFs::new(location)),
            watch: Some(location.to_path_buf()),
            windows_names: cfg!(windows),
        })
    }
}
