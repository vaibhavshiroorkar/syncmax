//! An in-memory store for the simulator, shared by every simulated device,
//! with the faults D18 must survive: lost writes, stale lists (recent
//! objects missing, recent deletes still shown), transient errors, and a
//! device dying in the middle of a call. Driven by one seeded generator,
//! so a seed replays exactly.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use crate::store::{ObjMeta, Store, StoreError, StoreResult};

/// Fault rates. All zero means a perfect store.
#[derive(Debug, Clone, Default)]
pub struct Faults {
    /// A put returns Ok but stores nothing.
    pub lost_write: f64,
    /// How long a new object or a delete may go unseen by a list, in ns
    /// (D18's S).
    pub stale_ns: i64,
    /// Chance that a list hides one object created (or shows one deleted)
    /// within `stale_ns`. An overwrite does not hide a path a list already
    /// showed (A: list lag is about new keys; checked for each provider in
    /// the real-provider runs).
    pub stale_rate: f64,
    /// A call fails with a transient error.
    pub error_rate: f64,
}

struct Obj {
    data: Vec<u8>,
    /// When the path last went from absent to present.
    created: i64,
    /// Unique per put, so a checker can cache what it decoded.
    version: u64,
}

struct Inner {
    objects: BTreeMap<String, Obj>,
    /// Deleted objects and when, kept while a list may still show them.
    gone: BTreeMap<String, (u64, i64)>,
    now: i64,
    rng: StdRng,
    faults: Faults,
    /// Per device handle: calls left before it crashes.
    crash: BTreeMap<usize, u32>,
    pub stats: MemStats,
    versions: u64,
}

#[derive(Debug, Clone, Default)]
pub struct MemStats {
    pub calls: u64,
    pub puts: u64,
    pub put_bytes: u64,
    pub deletes: u64,
    pub lost_writes: u64,
    pub crashes: u64,
}

/// One device's handle on the shared store. Clones share the objects.
#[derive(Clone)]
pub struct MemStore {
    inner: Arc<Mutex<Inner>>,
    /// Which device this handle belongs to, for crash points.
    tag: usize,
}

impl MemStore {
    pub fn new(seed: u64) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                objects: BTreeMap::new(),
                gone: BTreeMap::new(),
                now: 0,
                rng: StdRng::seed_from_u64(seed),
                faults: Faults::default(),
                crash: BTreeMap::new(),
                stats: MemStats::default(),
                versions: 0,
            })),
            tag: usize::MAX,
        }
    }

    /// A handle on the same objects for device `tag`.
    pub fn handle(&self, tag: usize) -> Self {
        Self {
            inner: self.inner.clone(),
            tag,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().expect("mem store lock")
    }

    pub fn set_now(&self, now: i64) {
        self.lock().now = now;
    }

    pub fn set_faults(&self, f: Faults) {
        self.lock().faults = f;
    }

    /// This handle's device dies during its `after`-th call from now.
    pub fn arm_crash(&self, after: u32) {
        let tag = self.tag;
        self.lock().crash.insert(tag, after.max(1));
    }

    pub fn disarm_crash(&self) {
        let tag = self.tag;
        self.lock().crash.remove(&tag);
    }

    pub fn stats(&self) -> MemStats {
        self.lock().stats.clone()
    }

    /// Paths and contents of every object really stored: ground truth for
    /// the simulator's checks, with no fault applied.
    pub fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        self.lock()
            .objects
            .iter()
            .map(|(p, o)| (p.clone(), o.data.clone()))
            .collect()
    }

    /// Every stored object's path and write version, no fault applied.
    pub fn versions(&self) -> BTreeMap<String, u64> {
        self.lock()
            .objects
            .iter()
            .map(|(p, o)| (p.clone(), o.version))
            .collect()
    }

    /// One object as really stored, no fault applied.
    pub fn raw(&self, path: &str) -> Option<Vec<u8>> {
        self.lock().objects.get(path).map(|o| o.data.clone())
    }

    /// Every stored byte, for the test that the store sees no plaintext.
    pub fn total_bytes(&self) -> u64 {
        self.lock()
            .objects
            .values()
            .map(|o| o.data.len() as u64)
            .sum()
    }

    /// Start of every call: count it, fire an armed crash, inject errors.
    /// Returns true if the call should crash after its effect (puts only
    /// decide that themselves).
    fn enter(&self, inner: &mut Inner) -> StoreResult<bool> {
        inner.stats.calls += 1;
        if let Some(left) = inner.crash.get_mut(&self.tag) {
            *left -= 1;
            if *left == 0 {
                inner.crash.remove(&self.tag);
                inner.stats.crashes += 1;
                return Ok(true);
            }
        }
        let rate = inner.faults.error_rate;
        if rate > 0.0 && inner.rng.random_bool(rate) {
            return Err(StoreError::Other("injected transient error".into()));
        }
        Ok(false)
    }
}

impl Store for MemStore {
    fn list(&self, prefix: &str) -> StoreResult<Vec<ObjMeta>> {
        let mut g = self.lock();
        if self.enter(&mut g)? {
            return Err(StoreError::Crashed);
        }
        let inner = &mut *g;
        let (now, stale, rate) = (inner.now, inner.faults.stale_ns, inner.faults.stale_rate);
        inner.gone.retain(|_, (_, at)| now - *at < stale);
        let mut out = Vec::new();
        for (p, o) in inner.objects.range(prefix.to_string()..) {
            if !p.starts_with(prefix) {
                break;
            }
            if now - o.created < stale && rate > 0.0 && inner.rng.random_bool(rate) {
                continue;
            }
            out.push(ObjMeta {
                path: p.clone(),
                size: o.data.len() as u64,
            });
        }
        for (p, (size, _)) in inner.gone.range(prefix.to_string()..) {
            if !p.starts_with(prefix) {
                break;
            }
            if rate > 0.0 && inner.rng.random_bool(rate) && !inner.objects.contains_key(p) {
                out.push(ObjMeta {
                    path: p.clone(),
                    size: *size,
                });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    fn get(&self, path: &str) -> StoreResult<Vec<u8>> {
        let mut g = self.lock();
        if self.enter(&mut g)? {
            return Err(StoreError::Crashed);
        }
        g.objects
            .get(path)
            .map(|o| o.data.clone())
            .ok_or_else(|| StoreError::NotFound(path.to_string()))
    }

    fn get_range(&self, path: &str, off: u64, len: u64) -> StoreResult<Vec<u8>> {
        let mut g = self.lock();
        if self.enter(&mut g)? {
            return Err(StoreError::Crashed);
        }
        let o = g
            .objects
            .get(path)
            .ok_or_else(|| StoreError::NotFound(path.to_string()))?;
        let end = off.checked_add(len).filter(|e| *e <= o.data.len() as u64);
        match end {
            Some(end) => Ok(o.data[off as usize..end as usize].to_vec()),
            None => Err(StoreError::Other(format!("range past the end of {path}"))),
        }
    }

    fn put(&self, path: &str, data: &[u8]) -> StoreResult<()> {
        let mut g = self.lock();
        let crash = self.enter(&mut g)?;
        let inner = &mut *g;
        // A crash may come before or after the write lands.
        if crash && inner.rng.random_bool(0.5) {
            return Err(StoreError::Crashed);
        }
        let lost = inner.faults.lost_write;
        if lost > 0.0 && inner.rng.random_bool(lost) {
            inner.stats.lost_writes += 1;
        } else {
            inner.stats.puts += 1;
            inner.stats.put_bytes += data.len() as u64;
            inner.gone.remove(path);
            let created = inner.objects.get(path).map_or(inner.now, |o| o.created);
            inner.versions += 1;
            let version = inner.versions;
            inner.objects.insert(
                path.to_string(),
                Obj {
                    data: data.to_vec(),
                    created,
                    version,
                },
            );
        }
        if crash {
            return Err(StoreError::Crashed);
        }
        Ok(())
    }

    fn delete(&self, path: &str) -> StoreResult<()> {
        let mut g = self.lock();
        if self.enter(&mut g)? {
            return Err(StoreError::Crashed);
        }
        let inner = &mut *g;
        if let Some(o) = inner.objects.remove(path) {
            inner.stats.deletes += 1;
            let now = inner.now;
            inner
                .gone
                .insert(path.to_string(), (o.data.len() as u64, now));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_perfect_store_round_trips() {
        let s = MemStore::new(1).handle(0);
        s.put("a/b", b"hello").unwrap();
        s.put("a/c/d", b"x").unwrap();
        s.put("b", b"y").unwrap();
        assert_eq!(s.get("a/b").unwrap(), b"hello");
        assert_eq!(s.get_range("a/b", 1, 3).unwrap(), b"ell");
        let paths: Vec<String> = s.list("a/").unwrap().into_iter().map(|m| m.path).collect();
        assert_eq!(paths, ["a/b", "a/c/d"]);
        s.delete("a/b").unwrap();
        s.delete("a/b").unwrap();
        assert_eq!(s.get("a/b"), Err(StoreError::NotFound("a/b".into())));
        assert!(s.get_range("b", 0, 2).is_err());
    }

    #[test]
    fn stale_lists_hide_new_objects_only_within_the_window() {
        let s = MemStore::new(7).handle(0);
        s.set_faults(Faults {
            stale_ns: 100,
            stale_rate: 1.0,
            ..Faults::default()
        });
        s.set_now(1000);
        s.put("x", b"1").unwrap();
        assert!(s.list("").unwrap().is_empty(), "hidden while fresh");
        s.delete("x").unwrap();
        assert_eq!(s.list("").unwrap().len(), 1, "a fresh delete still shows");
        assert!(s.get("x").is_err(), "but reads see it gone");
        s.set_now(1200);
        assert!(s.list("").unwrap().is_empty());
        s.put("y", b"2").unwrap();
        s.set_now(1301);
        assert_eq!(s.list("").unwrap().len(), 1, "visible after the window");
        s.put("y", b"3").unwrap();
        assert_eq!(s.list("").unwrap().len(), 1, "an overwrite stays listed");
    }

    #[test]
    fn lost_writes_and_crashes_happen_as_configured() {
        let root = MemStore::new(3);
        let s = root.handle(4);
        s.set_faults(Faults {
            lost_write: 1.0,
            ..Faults::default()
        });
        s.put("x", b"1").unwrap();
        assert!(s.get("x").is_err());
        assert_eq!(s.stats().lost_writes, 1);
        s.set_faults(Faults::default());
        s.arm_crash(2);
        s.put("y", b"1").unwrap();
        assert_eq!(s.get("y"), Err(StoreError::Crashed));
        assert_eq!(s.get("y").unwrap(), b"1", "one crash per arming");
        root.handle(5).put("z", b"2").unwrap();
    }
}
