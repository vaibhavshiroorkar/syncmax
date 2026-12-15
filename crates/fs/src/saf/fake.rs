//! A fake SAF provider for tests. It behaves like Android's
//! `FileSystemProvider` as read in the AOSP source (A, the emulator run of
//! the conformance suite checks the real one):
//!
//! - create and rename never fail on a taken name: they pick a free one
//!   ("name (1).ext"), and swap characters FAT refuses for `_`;
//! - a move keeps the name and fails if the target folder has it;
//! - deleting a folder deletes everything in it;
//! - mtimes are whole milliseconds.
//!
//! `before_move` runs just before each move, to play a race: another app
//! writing a file at the worst moment.

use std::collections::BTreeMap;
use std::io::{self, Cursor};
use std::sync::{Arc, Mutex};

use syncmax_types::Mtime;

use super::{Node, SafOps, join, split};
use crate::{ReadSeek, TempFile};

#[derive(Default)]
pub struct Tree {
    /// Path to (is folder, content, mtime in ms). The root "" is implicit.
    pub nodes: BTreeMap<String, (bool, Vec<u8>, i64)>,
    clock: i64,
}

impl Tree {
    fn is_dir(&self, path: &str) -> bool {
        path.is_empty() || self.nodes.get(path).is_some_and(|n| n.0)
    }

    fn tick(&mut self) -> i64 {
        self.clock += 1;
        1_600_000_000_000 + self.clock
    }

    /// Put a user file in, as another app would.
    pub fn put(&mut self, path: &str, data: &[u8]) {
        let t = self.tick();
        let mut dir = split(path).0;
        while !dir.is_empty() {
            self.nodes
                .entry(dir.to_string())
                .or_insert((true, Vec::new(), t));
            dir = split(dir).0;
        }
        self.nodes
            .insert(path.to_string(), (false, data.to_vec(), t));
    }

    fn children(&self, dir: &str) -> impl Iterator<Item = (&String, &(bool, Vec<u8>, i64))> {
        self.nodes
            .iter()
            .filter(move |(p, _)| split(p).0 == dir && !p.is_empty())
    }

    /// A free name for `name` in `dir`, as FileUtils.buildUniqueFile does.
    fn free_name(&self, dir: &str, name: &str, folder: bool) -> String {
        let name: String = name
            .chars()
            .map(|c| {
                if "\"*:<>?\\|".contains(c) || c < ' ' {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let (base, ext) = match name.rfind('.') {
            Some(i) if !folder && i > 0 => (&name[..i], &name[i..]),
            _ => (name.as_str(), ""),
        };
        let mut candidate = name.clone();
        let mut n = 1;
        while self.nodes.contains_key(&join(dir, &candidate)) {
            candidate = format!("{base} ({n}){ext}");
            n += 1;
        }
        candidate
    }
}

type Hook = Box<dyn FnMut(&mut Tree, &str, &str) + Send>;

#[derive(Clone, Default)]
pub struct FakeSaf {
    pub tree: Arc<Mutex<Tree>>,
    before_move: Arc<Mutex<Option<Hook>>>,
}

impl FakeSaf {
    /// Run `hook(tree, path, to_dir)` before every later move.
    pub fn before_move(&self, hook: impl FnMut(&mut Tree, &str, &str) + Send + 'static) {
        *self.before_move.lock().unwrap() = Some(Box::new(hook));
    }

    fn t(&self) -> std::sync::MutexGuard<'_, Tree> {
        self.tree.lock().unwrap()
    }
}

fn missing(path: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, path.to_string())
}

fn node(n: &(bool, Vec<u8>, i64)) -> Node {
    Node {
        dir: n.0,
        size: n.1.len() as u64,
        mtime: n.2 * 1_000_000,
    }
}

/// Rename `from` and everything under it to `to`.
fn relocate(t: &mut Tree, from: &str, to: &str) {
    let prefix = format!("{from}/");
    let moving: Vec<String> = t
        .nodes
        .keys()
        .filter(|p| *p == from || p.starts_with(&prefix))
        .cloned()
        .collect();
    for p in moving {
        let n = t.nodes.remove(&p).expect("listed");
        t.nodes.insert(format!("{to}{}", &p[from.len()..]), n);
    }
}

impl SafOps for FakeSaf {
    fn stat(&self, path: &str) -> io::Result<Option<Node>> {
        let t = self.t();
        if path.is_empty() {
            return Ok(Some(Node {
                dir: true,
                size: 0,
                mtime: 0,
            }));
        }
        Ok(t.nodes.get(path).map(node))
    }

    fn list(&self, dir: &str) -> io::Result<Vec<(String, Node)>> {
        let t = self.t();
        if !t.is_dir(dir) {
            return Err(missing(dir));
        }
        Ok(t.children(dir)
            .map(|(p, n)| (split(p).1.to_string(), node(n)))
            .collect())
    }

    fn create(&self, dir: &str, name: &str, folder: bool) -> io::Result<String> {
        let mut t = self.t();
        if !t.is_dir(dir) {
            return Err(missing(dir));
        }
        let path = join(dir, &t.free_name(dir, name, folder));
        let now = t.tick();
        t.nodes.insert(path.clone(), (folder, Vec::new(), now));
        Ok(path)
    }

    fn rename(&self, path: &str, name: &str) -> io::Result<String> {
        let mut t = self.t();
        let Some(n) = t.nodes.get(path) else {
            return Err(missing(path));
        };
        let dir = split(path).0.to_string();
        let to = join(&dir, &t.free_name(&dir, name, n.0));
        relocate(&mut t, path, &to);
        Ok(to)
    }

    fn move_to(&self, path: &str, to_dir: &str) -> io::Result<()> {
        if let Some(hook) = self.before_move.lock().unwrap().as_mut() {
            hook(&mut self.t(), path, to_dir);
        }
        let mut t = self.t();
        if !t.nodes.contains_key(path) {
            return Err(missing(path));
        }
        if !t.is_dir(to_dir) {
            return Err(missing(to_dir));
        }
        let to = join(to_dir, split(path).1);
        if t.nodes.contains_key(&to) {
            // FileSystemProvider: IllegalStateException("Already exists").
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, to));
        }
        relocate(&mut t, path, &to);
        Ok(())
    }

    fn delete(&self, path: &str) -> io::Result<()> {
        let mut t = self.t();
        if !t.nodes.contains_key(path) {
            return Err(missing(path));
        }
        let prefix = format!("{path}/");
        t.nodes.retain(|p, _| p != path && !p.starts_with(&prefix));
        Ok(())
    }

    fn open_read(&self, path: &str) -> io::Result<Box<dyn ReadSeek>> {
        let t = self.t();
        match t.nodes.get(path) {
            Some((false, data, _)) => Ok(Box::new(Cursor::new(data.clone()))),
            _ => Err(missing(path)),
        }
    }

    fn open_write(&self, path: &str) -> io::Result<Box<dyn TempFile>> {
        match self.t().nodes.get(path) {
            Some((false, _, _)) => Ok(Box::new(FakeFile {
                saf: self.clone(),
                path: path.to_string(),
            })),
            _ => Err(missing(path)),
        }
    }

    fn set_mtime(&self, path: &str, mtime: Mtime) -> io::Result<()> {
        let mut t = self.t();
        let n = t.nodes.get_mut(path).ok_or_else(|| missing(path))?;
        n.2 = mtime.div_euclid(1_000_000);
        Ok(())
    }
}

/// Writes go straight into the tree, like writes through a file descriptor.
struct FakeFile {
    saf: FakeSaf,
    path: String,
}

impl TempFile for FakeFile {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        let mut t = self.saf.t();
        let n = t
            .nodes
            .get_mut(&self.path)
            .ok_or_else(|| missing(&self.path))?;
        let end = offset as usize + data.len();
        if n.1.len() < end {
            n.1.resize(end, 0);
        }
        n.1[offset as usize..end].copy_from_slice(data);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
}
