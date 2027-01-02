//! Delete files on every device, remove them from this one only, or
//! download those again (D47).

use std::time::{Duration, Instant};

use syncmax_daemon::folder::now;
use syncmax_types::marked_dir;

use crate::{App, Error, Result};

/// How long another device gets to say that it holds the files. Its scan
/// or a big file it writes may hold up the answer.
const ANSWER_LIMIT: Duration = Duration::from_secs(20);
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// What [`App::remove_here`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Removed {
    pub files: usize,
    /// Files that stayed on this device, each with why.
    pub refused: Vec<(String, String)>,
}

impl App {
    /// Delete `paths` of folder `folder` on every device; a directory goes
    /// with everything in it. Each device that had a file keeps a copy in
    /// its history. Returns how many files that were.
    pub fn delete_files(&self, folder: &str, paths: &[String]) -> Result<usize> {
        let paths = paths.to_vec();
        self.with_engine(
            folder,
            Box::new(move |e| {
                let gone = e.delete(&paths, now())?.changed;
                Ok(gone
                    .iter()
                    .filter(|g| marked_dir(&g.path).is_none())
                    .count())
            }),
        )
    }

    /// Remove `paths` from this device only, to free their space. A file
    /// goes once another connected device says that it has it, so this
    /// waits for the answers.
    pub fn remove_here(&self, folder: &str, paths: &[String]) -> Result<Removed> {
        // One at a time: the engine keeps the outcome of the last only.
        let _one = self.removing.lock().expect("removing lock");
        let paths = paths.to_vec();
        let id = self.with_engine(folder, Box::new(move |e| e.start_removal(&paths)))?;
        let start = Instant::now();
        let status = loop {
            let s = self.look_engine(folder, Box::new(|e| Ok(e.removal())))?;
            if s.as_ref().is_none_or(|s| s.waiting == 0) {
                break s;
            }
            if start.elapsed() > ANSWER_LIMIT {
                break self.with_engine(
                    folder,
                    Box::new(|e| {
                        e.cancel_removal();
                        Ok(e.removal())
                    }),
                )?;
            }
            std::thread::sleep(LOOK_EVERY);
        };
        let s = status.filter(|s| s.id == id).ok_or_else(|| {
            Error::State("the folder restarted meanwhile; look at the list and try again".into())
        })?;
        Ok(Removed {
            files: s.removed.len(),
            refused: s.refused,
        })
    }

    /// Fetch files removed from this device again. Returns how many are on
    /// their way.
    pub fn download_here(&self, folder: &str, paths: &[String]) -> Result<usize> {
        let paths = paths.to_vec();
        self.with_engine(folder, Box::new(move |e| e.bring_back(&paths)))
    }
}
