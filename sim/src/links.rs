//! Links between simulated devices: up and down, frame queues and delivery
//! (with corrupted chunk payloads at the world's rate).

use std::collections::VecDeque;

use rand::Rng;
use syncmax_engine::{Frame, wire::Kind};
use syncmax_types::DeviceId;

use crate::world::{Call, World};

pub(crate) struct Link {
    pub up: bool,
    /// [0]: low index to high, [1]: high to low.
    pub q: [VecDeque<Vec<u8>>; 2],
}

impl World {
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
                // A crash in `connected` restarts the device, which takes
                // this link down again.
                if !self.links[&key].up {
                    break;
                }
            }
        } else {
            for (a, b) in [(i, ja), (j, ia)] {
                if let Some(e) = self.devices[a].engine.as_mut() {
                    e.disconnected(b);
                }
                // `disconnected` touches the disk too, so an armed crash can
                // fire here. Restart now: a crashed flag left for a later
                // call would restart the device at a random moment (seeds
                // 1382 and 1717).
                if self.devices[a].fs.crashed() {
                    self.restart(a);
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

    pub(crate) fn enqueue(&mut self, from: usize, to_id: DeviceId, frame: &Frame) {
        // Check both routes before delivery. A peer may ignore a leaked
        // edit, so final file equality alone cannot catch this.
        if let Some(Kind::Index(batch)) = &frame.kind
            && matches!(
                self.engine(from).direction(),
                syncmax_engine::Direction::ReceiveOnly { .. }
            )
        {
            for entry in &batch.entries {
                let row = self.engine(from).index().get_file(&entry.path).unwrap();
                // The version it started from was shared, and may go out
                // in the poll that changed it.
                let same = |e: &syncmax_types::Entry| {
                    e.deleted == entry.deleted && e.list_hash[..] == entry.list_hash[..]
                };
                assert!(
                    !row.is_some_and(|r| r.private && same(&r.entry)),
                    "private path announced: {}",
                    entry.path
                );
            }
        }
        if let Some(c) = self.cloud.as_mut()
            && to_id == c.vid
        {
            if c.devs[from].up {
                c.devs[from].to_peer.push_back(frame.clone());
            }
            return;
        }
        let to = self.device_index(to_id);
        let key = (from.min(to), from.max(to));
        let dir = usize::from(from > to);
        let link = self.links.get_mut(&key).unwrap();
        if link.up {
            link.q[dir].push_back(frame.to_bytes());
        }
    }

    /// Links the world holds up whose engines do not both know each other.
    pub fn link_mismatches(&self) -> Vec<(usize, usize)> {
        self.links
            .iter()
            .filter(|(_, l)| l.up)
            .map(|(k, _)| *k)
            .filter(|&(i, j)| {
                !self.engine(i).has_peer(&self.devices[j].id)
                    || !self.engine(j).has_peer(&self.devices[i].id)
            })
            .collect()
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
}
