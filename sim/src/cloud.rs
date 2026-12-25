//! The cloud in the simulated world (M3): one `MemStore` shared by every
//! device, with D18's faults, and per device a `CloudPeer` joined to its
//! engine by two frame queues. A device is "online" when that link is up.
//! In cloud-only runs no two devices ever link directly, so they are never
//! online together.

use std::collections::VecDeque;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use syncmax_crypto::{DeviceKey, FolderKey};
use syncmax_engine::Frame;
use syncmax_store::{Cache, CloudConfig, CloudPeer, Error, Faults, MemStore, StoreError, Timing};
use syncmax_types::DeviceId;

use crate::world::{Call, World};

const MINUTE: i64 = 60_000_000_000;
const HOUR: i64 = 60 * MINUTE;

/// D18's bounds scaled to simulated time: G 2 days, W 12 h, S 4 h.
pub fn sim_timing() -> Timing {
    Timing {
        grace: 48 * HOUR,
        commit_window: 12 * HOUR,
        staleness: 4 * HOUR,
        refresh_every: 10 * MINUTE,
        gc_every: 6 * HOUR,
        lease_wait: 10 * MINUTE,
        lease_ttl: 6 * HOUR,
        snap_every: 4,
    }
}

/// The store faults random phases run with; settling turns them off.
pub fn sim_faults() -> Faults {
    Faults {
        lost_write: 0.03,
        stale_ns: sim_timing().staleness,
        stale_rate: 0.3,
        error_rate: 0.02,
    }
}

pub struct CloudDev {
    pub peer: CloudPeer,
    pub up: bool,
    pub to_peer: VecDeque<Frame>,
    pub to_engine: VecDeque<Frame>,
    cache_name: String,
    /// Keeps the in-memory cache alive across simulated crashes.
    _keeper: Cache,
}

pub struct Cloud {
    pub store: MemStore,
    pub folder_key: FolderKey,
    pub timing: Timing,
    pub vid: DeviceId,
    pub devs: Vec<CloudDev>,
    /// Which devices run GC.
    pub gc: Vec<bool>,
    /// Test-only: timing that breaks D18 is let through (the negative test).
    pub unsafe_gc: bool,
    /// One device online at a time and no direct links (never together).
    pub alone: bool,
    rng: StdRng,
}

/// Device keys for a cloud world: real Ed25519 keys, since log segments
/// are signed and checked against the device id.
pub fn device_key(i: usize) -> DeviceKey {
    DeviceKey::from_bytes(&[i as u8 + 1; 32])
}

impl Cloud {
    pub fn new(seed: u64, folder_key: FolderKey) -> Self {
        Self {
            store: MemStore::new(seed ^ 0x5eed_c10d),
            folder_key,
            timing: sim_timing(),
            vid: DeviceId([0; 32]),
            devs: Vec::new(),
            gc: Vec::new(),
            unsafe_gc: false,
            alone: true,
            rng: StdRng::seed_from_u64(seed ^ 0xc10d_5eed),
        }
    }
}

impl World {
    pub fn cloud(&self) -> &Cloud {
        self.cloud.as_ref().expect("a cloud world")
    }

    pub(crate) fn cloud_mut(&mut self) -> &mut Cloud {
        self.cloud.as_mut().expect("a cloud world")
    }

    fn new_peer(&mut self, d: usize, cache: Cache) -> CloudPeer {
        let members = self.devices.iter().map(|x| x.id).collect();
        let folder = self.devices[d].cfg.folder;
        let c = self.cloud_mut();
        let cfg = CloudConfig {
            folder,
            folder_key: c.folder_key.clone(),
            store_name: "sim".into(),
            members,
            timing: c.timing.clone(),
            gc: c.gc[d],
            unsafe_gc: c.unsafe_gc,
        };
        let rng = StdRng::seed_from_u64(c.rng.random());
        CloudPeer::new(cfg, device_key(d), Box::new(c.store.handle(d)), cache, rng)
            .expect("cloud peer")
    }

    /// Give every device its cloud peer (link down).
    pub fn add_cloud_peers(&mut self, seed: u64) {
        for d in 0..self.devices.len() {
            let name = format!("syncmax-sim-cloud-{seed}-{d}-{}", self.devices[d].db_name());
            let keeper = Cache::open_memory(&name).expect("cloud cache");
            let peer = self.new_peer(d, Cache::open_memory(&name).expect("cloud cache"));
            let vid = peer.peer_id();
            let c = self.cloud_mut();
            c.vid = vid;
            c.devs.push(CloudDev {
                peer,
                up: false,
                to_peer: VecDeque::new(),
                to_engine: VecDeque::new(),
                cache_name: name,
                _keeper: keeper,
            });
        }
    }

    /// After a crash: a new cloud peer over the same cache, link down.
    pub(crate) fn restart_cloud(&mut self, d: usize) {
        if self.cloud.is_none() {
            return;
        }
        let name = self.cloud().devs[d].cache_name.clone();
        let s = self.cloud().devs[d].peer.status();
        self.stats.packs_deleted += s.packs_deleted;
        self.stats.snapshots += s.snapshots_written;
        let peer = self.new_peer(d, Cache::open_memory(&name).expect("cloud cache"));
        let c = &mut self.cloud_mut().devs[d];
        c.peer = peer;
        c.up = false;
        c.to_peer.clear();
        c.to_engine.clear();
    }

    pub fn cloud_up(&self, d: usize) -> bool {
        self.cloud.as_ref().is_some_and(|c| c.devs[d].up)
    }

    /// Connect or disconnect a device's engine and its cloud peer.
    pub fn set_cloud_link(&mut self, d: usize, up: bool) {
        if self.cloud_up(d) == up {
            return;
        }
        let vid = self.cloud().vid;
        if up {
            let hello = self.cloud_mut().devs[d].peer.connected().expect("hello");
            self.cloud_mut().devs[d].up = true;
            self.cloud_mut().devs[d].to_engine.push_back(hello);
            if let Call::Done(frames) = self.call(d, |e, _| e.connected(vid))
                && self.cloud_up(d)
            {
                self.cloud_mut().devs[d].to_peer.extend(frames);
            }
        } else {
            let c = &mut self.cloud_mut().devs[d];
            c.up = false;
            c.to_peer.clear();
            c.to_engine.clear();
            c.peer.disconnected();
            if let Some(e) = self.devices[d].engine.as_mut() {
                e.disconnected(vid);
            }
            if self.devices[d].fs.crashed() {
                self.restart(d);
            }
        }
    }

    /// A cloud peer call failed: a simulated crash restarts the device;
    /// anything else is a bug and stops the run.
    fn cloud_failed(&mut self, d: usize, e: Error) {
        match e {
            Error::Store(StoreError::Crashed) => self.restart(d),
            e => panic!("cloud peer of d{d}: {e}"),
        }
    }

    /// Let the device's cloud peer do its work (refresh, upload, GC).
    pub fn cloud_work(&mut self, d: usize) {
        let now = self.clock(d);
        match self.cloud_mut().devs[d].peer.work(now) {
            Ok(frames) => {
                let c = &mut self.cloud_mut().devs[d];
                if c.up {
                    c.to_engine.extend(frames);
                }
            }
            Err(e) => self.cloud_failed(d, e),
        }
    }

    /// Deliver up to `n` frames each way between engine and cloud peer.
    /// Returns how many moved.
    pub fn cloud_deliver(&mut self, d: usize, n: usize) -> usize {
        let vid = self.cloud().vid;
        let mut moved = 0;
        for _ in 0..n {
            let Some(f) = self.cloud_mut().devs[d].to_peer.pop_front() else {
                break;
            };
            moved += 1;
            match self.cloud_mut().devs[d].peer.handle(f) {
                Ok(replies) => self.cloud_mut().devs[d].to_engine.extend(replies),
                Err(e) => {
                    self.cloud_failed(d, e);
                    return moved;
                }
            }
        }
        for _ in 0..n {
            let Some(f) = self.cloud_mut().devs[d].to_engine.pop_front() else {
                break;
            };
            moved += 1;
            self.stats.frames += 1;
            if let Call::Done(replies) = self.call(d, |e, now| e.handle(vid, f, now))
                && self.cloud_up(d)
            {
                self.cloud_mut().devs[d].to_peer.extend(replies);
            }
        }
        moved
    }

    pub fn cloud_queued(&self, d: usize) -> usize {
        self.cloud
            .as_ref()
            .map_or(0, |c| c.devs[d].to_peer.len() + c.devs[d].to_engine.len())
    }
}

impl World {
    /// Data the cloud peers wrote or deleted so far, to tell a quiet round.
    fn cloud_written(&self) -> u64 {
        self.cloud()
            .devs
            .iter()
            .map(|c| {
                let s = c.peer.status();
                s.segments_written + s.packs_written + s.packs_deleted
            })
            .sum()
    }

    /// What has to stay the same for a round to count as quiet: data the
    /// cloud peers wrote and `d`'s index. Frames alone do not count: every
    /// session opens with hellos.
    fn progress(&self, d: usize) -> (u64, [u8; 32], u64, usize) {
        let s = self.engine(d).status().unwrap();
        (self.cloud_written(), s.state_hash, s.needs, s.in_flight)
    }

    /// Hand frames between `d`'s engine and its cloud peer until neither
    /// has more to say.
    fn cloud_exchange(&mut self, d: usize) {
        for _ in 0..200 {
            while self.cloud_queued(d) > 0 {
                self.cloud_deliver(d, 64);
            }
            self.poll(d);
            self.cloud_work(d);
            if self.cloud_queued(d) == 0 {
                return;
            }
        }
        panic!("d{d}: engine and cloud peer never stop talking");
    }

    /// Run `d` online with the cloud until nothing moves. Returns true if
    /// anything moved.
    fn run_online(&mut self, d: usize, approve_guard: bool) -> bool {
        let mut any = false;
        let mut quiet = 0;
        for _ in 0..60 {
            self.advance(self.cloud().timing.refresh_every);
            let before = self.progress(d);
            // A crash takes the link down; the device comes back online.
            self.set_cloud_link(d, true);
            self.scan(d);
            self.cloud_exchange(d);
            if approve_guard {
                self.engine_mut(d).approve_guard(u64::MAX);
            }
            let idle = self.engine(d).status().unwrap().idle
                && !self.cloud().devs[d].peer.status().uploading;
            let moved = before != self.progress(d);
            any |= moved;
            quiet = if idle && !moved { quiet + 1 } else { 0 };
            if quiet >= 2 {
                break;
            }
        }
        any
    }

    /// `d` online with the cloud for a few refresh rounds, faults and all:
    /// a stretch of real use, so random runs commit whole uploads.
    pub fn cloud_burst(&mut self, d: usize, rounds: usize) {
        if self.cloud().alone {
            for e in (0..self.devices.len()).filter(|&e| e != d) {
                self.set_cloud_link(e, false);
            }
        }
        for _ in 0..rounds {
            self.advance(self.cloud().timing.refresh_every);
            self.set_cloud_link(d, true);
            self.scan(d);
            self.cloud_exchange(d);
        }
    }

    /// `d` alone online with the cloud, until nothing moves; then offline.
    pub fn cloud_session(&mut self, d: usize) -> bool {
        for e in 0..self.devices.len() {
            if e != d {
                self.set_cloud_link(e, false);
            }
        }
        let moved = self.run_online(d, true);
        self.set_cloud_link(d, false);
        moved
    }

    /// Settle a cloud world with faults off. Cloud-only worlds take turns,
    /// one device online at a time; mixed worlds bring every link up.
    pub(crate) fn settle_cloud(&mut self, approve_guard: bool) -> bool {
        let n = self.devices.len();
        {
            let c = self.cloud();
            c.store.set_faults(Faults::default());
            for d in 0..n {
                c.store.handle(d).disarm_crash();
            }
        }
        for dev in &mut self.devices {
            dev.fs.set_unplugged(false);
        }
        let alone = self.cloud().alone;
        let mut quiet = 0;
        for _ in 0..40 {
            let mut moved = false;
            if alone {
                for d in 0..n {
                    moved |= self.cloud_session(d);
                }
            } else {
                for i in 0..n {
                    for j in i + 1..n {
                        self.set_link(i, j, true);
                    }
                }
                for d in 0..n {
                    moved |= self.run_online(d, approve_guard);
                    while self.queued() > 0 {
                        moved = true;
                        for i in 0..n {
                            for j in 0..n {
                                if i != j {
                                    while self.deliver(i, j) {}
                                }
                            }
                        }
                    }
                }
            }
            let idle = (0..n).all(|d| self.engine(d).status().unwrap().idle);
            quiet = if idle && !moved { quiet + 1 } else { 0 };
            if quiet >= 2 {
                return true;
            }
        }
        false
    }
}
