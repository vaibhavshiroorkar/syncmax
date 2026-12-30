//! Rename and move items of a folder, and make new directories in it (D52).

use syncmax_daemon::folder::now;

use crate::files::base;
use crate::{App, Error, Result};

/// What [`App::move_items`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moved {
    pub items: usize,
    /// Items that stayed where they were, each with why.
    pub refused: Vec<(String, String)>,
}

impl App {
    /// Give the file or directory at `path` another name, in the same
    /// directory. Refused, with nothing changed, if the name is taken or if
    /// the new one would not reach the other devices.
    pub fn rename_item(&self, folder: &str, path: &str, name: &str) -> Result<()> {
        let name = checked_name(name)?;
        let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        let to = join(dir, name);
        if to == path {
            return Ok(());
        }
        let items = vec![(path.to_string(), to)];
        self.with_engine(folder, Box::new(move |e| e.move_items(&items, now())))?;
        Ok(())
    }

    /// Move files and directories into directory `dir` ("" for the top).
    /// What is in it already stays. Refused as a whole if one cannot go.
    pub fn move_items(&self, folder: &str, paths: &[String], dir: &str) -> Result<Moved> {
        let items: Vec<_> = paths
            .iter()
            .map(|p| (p.clone(), join(dir, base(p))))
            .filter(|(from, to)| from != to)
            .collect();
        if items.is_empty() {
            return Err(Error::State("Already in this folder.".into()));
        }
        let asked = items.len();
        let done = self.with_engine(folder, Box::new(move |e| e.move_items(&items, now())))?;
        Ok(Moved {
            items: asked - done.failed.len(),
            refused: done.failed,
        })
    }

    /// Make directory `name` in `dir` ("" for the top); returns its path.
    /// Sync knows files only: the other devices get it with its first file.
    pub fn make_dir(&self, folder: &str, dir: &str, name: &str) -> Result<String> {
        let path = join(dir, checked_name(name)?);
        let made = path.clone();
        self.with_engine(folder, Box::new(move |e| e.make_dir(&path)))?;
        Ok(made)
    }
}

/// A name as the user typed it. A wrong one is refused, not corrected: the
/// user would look for the item under the name they gave.
fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::State("Type a name.".into()));
    }
    if name.contains(['/', '\\']) {
        return Err(Error::State("A name cannot contain / or \\.".into()));
    }
    Ok(name)
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}
