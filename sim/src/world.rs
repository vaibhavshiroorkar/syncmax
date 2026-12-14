//! The simulated world: devices, links between them, a clock, and the
//! record of what users did, all driven by one seeded random generator.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use syncmax_chunker::ChunkKey;
use syncmax_engine::{Config, Engine, Frame, wire::Kind};
use syncmax_fs::MemFs;
use syncmax_index::Index;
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
}

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub frames: u64,
    pub wire_bytes: u64,
    /// Bytes of chunk payloads delivered.
    pub chunk_bytes: u64,
    pub crashes: u64,
    pub corruptions: u64,
}

pub struct Device {
    pub name: String,
    pub id: DeviceId,
    pub fs: MemFs,
    engine: Option<Engine<MemFs>>,
    db: String,
    /// Keeps the in-memory index alive across simulated crashes.
    _keeper: Index,
    pub skew: Mtime,
    seen_seq: u64,
    pub cfg: Config,
}

struct Link {
    up: bool,
    /// [0]: low index to high, [1]: high to low.
    q: [VecDeque<Vec<u8>>; 2],
}

pub struct World {
    pub devices: Vec<Device>,
    links: BTreeMap<(usize, usize), Link>,
    pub rng: StdRng,
    pub now: Mtime,
    pub obs: Observed,
    pub stats: Stats,
    /// Chance that a delivered chunk payload gets one bit flipped.
    pub corrupt_rate: f64,
    pub key: ChunkKey,
}

static DB_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Outcome of one engine call.
pub enum Call<T> {
    Done(T),
    Crashed,
}

impl World {
    pub fn new(seed: u64, devices: usize) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        let key = ChunkKey(rng.random());
        let folder = FolderId(rng.random());
        let ids: Vec<DeviceId> = (0..devices).map(|i| DeviceId([i as u8 + 1; 32])).collect();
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
                retention: syncmax_engine::DEFAULT_RETENTION,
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
            self.obs.rows.insert(row_of(&r.entry));
        }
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
    }

    pub fn link_up(&self, i: usize, j: usize) -> bool {
        self.links[&(i.min(j), i.max(j))].up
    }

    pub fn set_link(&mut self, i: usize, j: usize, up: bool) {
        let key = (i.min(j), i.max(j));
        if self.links[&key].up == up {
            return;
        }
        let link = self.links.get_mut(&key).unwrap();
        link.up = up;
        link.q[0].clear();
        link.q[1].clear();
        let (ia, ja) = (self.devices[i].id, self.devices[j].id);
        if up {
            for (a, b) in [(i, ja), (j, ia)] {
                if let Call::Done(frames) = self.call(a, |e, _| e.connected(b)) {
                    for f in frames {
                        self.enqueue(a, b, &f);
                    }
                }
            }
        } else {
            for (a, b) in [(i, ja), (j, ia)] {
                if let Some(e) = self.devices[a].engine.as_mut() {
                    e.disconnected(b);
                }
            }
        }
    }

    fn device_index(&self, id: DeviceId) -> usize {
        self.devices
            .iter()
            .position(|d| d.id == id)
            .expect("known device")
    }

    fn enqueue(&mut self, from: usize, to_id: DeviceId, frame: &Frame) {
        let to = self.device_index(to_id);
        let key = (from.min(to), from.max(to));
        let dir = usize::from(from > to);
        let link = self.links.get_mut(&key).unwrap();
        if link.up {
            link.q[dir].push_back(frame.to_bytes());
        }
    }

    /// Frames waiting on all links.
    pub fn queued(&self) -> usize {
        self.links
            .values()
            .map(|l| l.q[0].len() + l.q[1].len())
            .sum()
    }

    /// Deliver the next frame on a link direction, if any. Returns true if one was delivered.
    pub fn deliver(&mut self, i: usize, j: usize) -> bool {
        let key = (i.min(j), i.max(j));
        let dir = usize::from(i > j);
        let Some(bytes) = self.links.get_mut(&key).unwrap().q[dir].pop_front() else {
            return false;
        };
        self.stats.frames += 1;
        self.stats.wire_bytes += bytes.len() as u64;
        let mut frame = Frame::from_bytes(&bytes).expect("frames decode");
        if let Some(Kind::Chunks(c)) = frame.kind.as_mut() {
            for item in c.items.iter_mut() {
                self.stats.chunk_bytes += item.data.len() as u64;
                if !item.data.is_empty() && self.rng.random_bool(self.corrupt_rate) {
                    let at = self.rng.random_range(0..item.data.len());
                    item.data[at] ^= 1;
                    self.stats.corruptions += 1;
                }
            }
        }
        let from = self.devices[i].id;
        if let Call::Done(replies) = self.call(j, |e, now| e.handle(from, frame, now)) {
            for f in replies {
                self.enqueue(j, from, &f);
            }
        }
        true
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
        let n = self.devices.len();
        for d in 0..n {
            self.devices[d].fs.set_unplugged(false);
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
                    self.engine_mut(d).approve_guard();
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
