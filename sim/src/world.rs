//! The simulated world: devices, links between them, a clock, and the
//! record of what users did, all driven by one seeded random generator.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use syncmax_chunker::ChunkKey;
use syncmax_crypto::FolderKey;
use syncmax_engine::{Config, Engine, ScanReport};
use syncmax_fs::MemFs;
use syncmax_index::Index;
use syncmax_store::Timing;

use crate::check_cloud::StoreCheck;
use crate::cloud::{Cloud, device_key};
use crate::links::Link;
use syncmax_types::{DeviceId, FolderId, Mtime};

/// One version as recorded in some index, in a form that can sit in a set.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub path: String,
    pub version: Vec<(DeviceId, u64)>,
    pub list_hash: [u8; 32],
    pub deleted: bool,
}

/// What happened, for the invariant checks.
#[derive(Default)]
pub struct Observed {
    /// Versions scans recorded: the user's own actions.
    pub scanned: BTreeSet<Row>,
    /// Every version any index recorded.
    pub rows: BTreeSet<Row>,
    /// BLAKE3 of every content a user wrote.
    pub written: HashSet<[u8; 32]>,
    /// The first broken store invariants (I6, I7) of a cloud run.
    pub store: Vec<String>,
    /// What was wrong while files were still removed from some devices
    /// only (D47), before they were all brought back.
    pub away: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub frames: u64,
    pub wire_bytes: u64,
    /// Bytes of chunk payloads delivered.
    pub chunk_bytes: u64,
    pub crashes: u64,
    pub corruptions: u64,
    /// Packs the cloud GC deleted (D18), across restarts.
    pub packs_deleted: u64,
    /// Log snapshots written (compaction), across restarts.
    pub snapshots: u64,
    /// App actions (restore, resolve) that ran, and that were refused.
    pub app_done: u64,
    pub app_refused: u64,
    /// Files removed from one device only, and brought back (D47).
    pub removed_here: u64,
    pub brought_back: u64,
}

pub struct Device {
    pub name: String,
    pub id: DeviceId,
    pub fs: MemFs,
    pub(crate) engine: Option<Engine<MemFs>>,
    db: String,
    /// Keeps the in-memory index alive across simulated crashes.
    _keeper: Index,
    pub skew: Mtime,
    seen_seq: u64,
    pub cfg: Config,
}

pub struct World {
    pub devices: Vec<Device>,
    pub(crate) links: BTreeMap<(usize, usize), Link>,
    pub rng: StdRng,
    pub now: Mtime,
    pub obs: Observed,
    pub stats: Stats,
    /// Chance that a delivered chunk payload gets one bit flipped.
    pub corrupt_rate: f64,
    pub key: ChunkKey,
    /// The cloud store and each device's cloud peer, in cloud runs (M3).
    pub cloud: Option<Cloud>,
    pub(crate) store_check: StoreCheck,
}

static DB_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Outcome of one engine call.
pub enum Call<T> {
    Done(T),
    Crashed,
}

impl Device {
    pub fn db_name(&self) -> &str {
        &self.db
    }
}

impl World {
    pub fn new(seed: u64, devices: usize) -> Self {
        Self::build(seed, devices, None)
    }

    /// A world with a cloud store: device ids are real keys (logs are
    /// signed) and the chunk key comes from the folder key. `gc` says which
    /// devices run GC. Timing that breaks D18 is let through for the
    /// negative test.
    pub fn with_cloud(seed: u64, devices: usize, gc: &[bool], timing: Timing) -> Self {
        let mut w = Self::build(seed, devices, Some(seed));
        let c = w.cloud.as_mut().expect("cloud");
        c.gc = gc.to_vec();
        c.unsafe_gc = !timing.safe();
        c.timing = timing;
        c.store.set_now(w.now);
        w.add_cloud_peers(seed);
        w
    }

    fn build(seed: u64, devices: usize, cloud: Option<u64>) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        // Drawn in every world, so worlds without a cloud replay as before.
        let drawn = ChunkKey(rng.random());
        let folder = FolderId(rng.random());
        let (key, ids, cloud) = match cloud {
            None => (
                drawn,
                (0..devices)
                    .map(|i| DeviceId([i as u8 + 1; 32]))
                    .collect::<Vec<_>>(),
                None,
            ),
            Some(s) => {
                let fk = FolderKey(StdRng::seed_from_u64(s ^ 0x00f0_1de4).random());
                let ids = (0..devices).map(|i| device_key(i).id()).collect();
                (fk.chunk_key(), ids, Some(Cloud::new(s, fk)))
            }
        };
        let names: BTreeMap<DeviceId, String> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, format!("d{i}")))
            .collect();
        let mut out = Self {
            devices: Vec::new(),
            links: BTreeMap::new(),
            now: 1_797_000_000_000_000_000,
            obs: Observed::default(),
            stats: Stats::default(),
            corrupt_rate: 0.0,
            key: key.clone(),
            rng,
            cloud,
            store_check: StoreCheck::default(),
        };
        for (i, id) in ids.iter().enumerate() {
            let db = format!(
                "syncmax-sim-{seed}-{i}-{}",
                DB_COUNTER.fetch_add(1, Ordering::Relaxed)
            );
            let keeper = Index::open_memory(&db).expect("open index");
            let cfg = Config {
                device: *id,
                folder,
                chunk_key: key.clone(),
                device_names: names.clone(),
                windows_names: false,
            };
            let fs = MemFs::new();
            let skew = out.rng.random_range(-5_000_000_000..5_000_000_000);
            fs.set_clock(out.now + skew);
            let engine = Engine::create(cfg.clone(), fs.clone(), Index::open_memory(&db).unwrap())
                .expect("create engine");
            out.devices.push(Device {
                name: format!("d{i}"),
                id: *id,
                fs,
                engine: Some(engine),
                db,
                _keeper: keeper,
                skew,
                seen_seq: 0,
                cfg,
            });
            out.protect_ignored(i);
        }
        for i in 0..devices {
            for j in i + 1..devices {
                out.links.insert(
                    (i, j),
                    Link {
                        up: false,
                        q: [VecDeque::new(), VecDeque::new()],
                    },
                );
            }
        }
        out
    }

    pub fn clock(&self, d: usize) -> Mtime {
        self.now + self.devices[d].skew
    }

    pub fn advance(&mut self, ns: Mtime) {
        self.now += ns;
        if let Some(c) = &self.cloud {
            c.store.set_now(self.now);
        }
        for d in 0..self.devices.len() {
            let c = self.clock(d);
            self.devices[d].fs.set_clock(c);
        }
    }

    pub fn engine(&self, d: usize) -> &Engine<MemFs> {
        self.devices[d].engine.as_ref().expect("engine running")
    }

    pub fn engine_mut(&mut self, d: usize) -> &mut Engine<MemFs> {
        self.devices[d].engine.as_mut().expect("engine running")
    }

    /// Run one engine call; restart the device if it crashed. A failure that
    /// is not a simulated crash is an engine bug: it panics with the seed's
    /// context in the message.
    pub fn call<T>(
        &mut self,
        d: usize,
        f: impl FnOnce(&mut Engine<MemFs>, Mtime) -> syncmax_engine::Result<T>,
    ) -> Call<T> {
        let now = self.clock(d);
        let result = f(self.engine_mut(d), now);
        self.observe(d);
        if self.devices[d].fs.crashed() {
            self.restart(d);
            return Call::Crashed;
        }
        match result {
            Ok(v) => Call::Done(v),
            Err(e) => panic!("engine error on {}: {e}", self.devices[d].name),
        }
    }

    /// A user action through the app (restore a version, resolve a
    /// conflict). What it records counts as a user change, like a scan's.
    /// Returns Some(true) if it ran, Some(false) if the engine refused (a
    /// normal answer: the user tries again), None if the device crashed.
    pub fn app_call(
        &mut self,
        d: usize,
        f: impl FnOnce(&mut Engine<MemFs>, Mtime) -> syncmax_engine::Result<ScanReport>,
    ) -> Option<bool> {
        let before = self.engine(d).index().local_seq().unwrap();
        let r = self.call(d, |e, now| match f(e, now) {
            Ok(r) => Ok(Some(r)),
            Err(syncmax_engine::Error::Refused(_)) => Ok(None),
            Err(e) => Err(e),
        });
        match r {
            Call::Done(Some(report)) => {
                self.stats.app_done += 1;
                for e in &report.changed {
                    self.obs.scanned.insert(row_of(e));
                }
                Some(true)
            }
            Call::Done(None) => {
                self.stats.app_refused += 1;
                Some(false)
            }
            Call::Crashed => {
                // What it recorded before the crash is the user's change too.
                let rows = self.engine(d).index().files_since(before, usize::MAX >> 1);
                for r in rows.unwrap().into_iter().filter(|r| !r.private) {
                    self.obs.scanned.insert(row_of(&r.entry));
                }
                None
            }
        }
    }

    /// Ask to remove files from this device only (D47). They go once a
    /// peer answers. Returns as [`World::app_call`] does.
    pub fn start_removal(&mut self, d: usize, paths: &[String]) -> Option<bool> {
        self.app_call(d, |e, _| e.start_removal(paths).map(|_| Default::default()))
    }

    /// Rename or move items from the app (D52). Returns as
    /// [`World::app_call`] does.
    pub fn move_items(&mut self, d: usize, items: &[(String, String)]) -> Option<bool> {
        let held = |w: &Self| {
            let mut all: Vec<_> = w.devices[d].fs.user_files().into_values().collect();
            all.sort();
            all
        };
        let before = held(self);
        let r = self.app_call(d, |e, now| e.move_items(items, now).map(|m| m.report));
        assert!(before == held(self), "a move changed content: {items:?}");
        r
    }

    pub fn make_dir(&mut self, d: usize, path: &str) -> Option<bool> {
        self.app_call(d, |e, _| e.make_dir(path).map(|()| Default::default()))
    }

    pub fn bring_back(&mut self, d: usize, paths: &[String]) -> Option<bool> {
        let mut n = 0;
        let r = self.app_call(d, |e, _| {
            n = e.bring_back(paths)?;
            Ok(Default::default())
        });
        self.stats.brought_back += n as u64;
        r
    }

    /// Files removed from this device only.
    pub fn away(&self, d: usize) -> Vec<String> {
        let mut out = Vec::new();
        self.engine(d)
            .index()
            .for_each_file(|r| {
                if !r.entry.deleted && !r.here() {
                    out.push(r.entry.path);
                }
            })
            .unwrap();
        out
    }

    pub fn bring_back_all(&mut self, d: usize) {
        self.engine_mut(d).cancel_removal();
        let away = self.away(d);
        if !away.is_empty() {
            self.stats.removed_here += away.len() as u64;
            assert_eq!(self.bring_back(d, &away), Some(true));
        }
    }

    /// Record index rows written since the last look.
    fn observe(&mut self, d: usize) {
        let dev = &mut self.devices[d];
        let Some(engine) = dev.engine.as_ref() else {
            return;
        };
        let rows = engine
            .index()
            .files_since(dev.seen_seq, usize::MAX >> 1)
            .unwrap();
        for r in rows {
            dev.seen_seq = dev.seen_seq.max(r.seq);
            if !r.private {
                self.obs.rows.insert(row_of(&r.entry));
            }
        }
    }

    /// Change what device `d` ignores, as from the app (D28). From then
    /// on, any engine call that touches a path it ignores is an I2
    /// violation. Returns as [`World::app_call`] does.
    pub fn set_ignores(&mut self, d: usize, s: syncmax_engine::IgnoreSettings) -> Option<bool> {
        let r = self.app_call(d, |e, now| e.set_ignores(s, now));
        self.protect_ignored(d);
        r
    }

    /// Point the audit file system at what the engine ignores now: after a
    /// change, and after a restart reads the settings from the index.
    fn protect_ignored(&mut self, d: usize) {
        let ig = self.engine(d).ignores().clone();
        self.devices[d]
            .fs
            .set_protected(Some(std::rc::Rc::new(move |p: &str| ig.is_ignored(p))));
    }

    /// Turn Windows name rules on or off for a device (reopens its engine).
    pub fn set_windows_names(&mut self, d: usize, on: bool) {
        let dev = &mut self.devices[d];
        dev.cfg.windows_names = on;
        dev.engine = None;
        let ix = Index::open_memory(&dev.db).unwrap();
        dev.engine = Some(Engine::open(dev.cfg.clone(), dev.fs.clone(), ix).expect("reopen"));
    }

    pub fn restart(&mut self, d: usize) {
        self.stats.crashes += 1;
        self.devices[d].engine = None;
        self.devices[d].fs.restart();
        let keys: Vec<(usize, usize)> = self
            .links
            .keys()
            .copied()
            .filter(|&(i, j)| i == d || j == d)
            .collect();
        for k in keys {
            self.set_link(k.0, k.1, false);
        }
        let dev = &mut self.devices[d];
        let ix = Index::open_memory(&dev.db).unwrap();
        dev.engine = Some(Engine::open(dev.cfg.clone(), dev.fs.clone(), ix).expect("reopen"));
        self.protect_ignored(d);
        self.restart_cloud(d);
    }

    /// I6 and I7 on the store as it is now (empty without a cloud).
    pub fn check_store(&mut self) -> Vec<String> {
        let mut sc = std::mem::take(&mut self.store_check);
        let out = sc.check(self);
        self.store_check = sc;
        out
    }

    /// Poll a device and send what it produced.
    pub fn poll(&mut self, d: usize) {
        if let Call::Done(out) = self.call(d, |e, now| e.poll(now)) {
            for (to, f) in out {
                self.enqueue(d, to, &f);
            }
        }
    }

    pub fn scan(&mut self, d: usize) {
        if let Call::Done(report) = self.call(d, |e, now| e.scan(now)) {
            for e in &report.changed {
                self.obs.scanned.insert(row_of(e));
            }
        }
    }

    pub fn write(&mut self, d: usize, path: &str, data: &[u8]) {
        self.obs.written.insert(*blake3::hash(data).as_bytes());
        self.devices[d].fs.user_write(path, data);
    }

    /// Bring every device and link up and run until nothing moves.
    /// Returns false if it did not settle within the round limit.
    pub fn settle(&mut self, approve_guard: bool) -> bool {
        if self.cloud.is_some() {
            return self.settle_cloud(approve_guard);
        }
        let n = self.devices.len();
        for dev in &mut self.devices {
            dev.fs.set_unplugged(false);
        }
        for i in 0..n {
            for j in i + 1..n {
                self.set_link(i, j, true);
            }
        }
        let mut quiet = 0;
        for _ in 0..400 {
            self.advance(1_000_000);
            let before = self.stats.frames;
            for d in 0..n {
                self.scan(d);
                self.poll(d);
                if approve_guard {
                    self.engine_mut(d).approve_guard(u64::MAX);
                }
            }
            while self.queued() > 0 {
                for i in 0..n {
                    for j in 0..n {
                        if i != j {
                            while self.deliver(i, j) {}
                        }
                    }
                }
            }
            let idle = (0..n).all(|d| self.engine(d).status().unwrap().idle);
            quiet = if idle && self.stats.frames == before {
                quiet + 1
            } else {
                0
            };
            if quiet >= 2 {
                return true;
            }
        }
        false
    }
}

pub fn row_of(e: &syncmax_types::Entry) -> Row {
    Row {
        path: e.path.clone(),
        version: e.version.pairs().to_vec(),
        list_hash: e.list_hash,
        deleted: e.deleted,
    }
}
