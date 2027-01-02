//! The invariants (plan, "Simulator invariants"), checked once the world has
//! settled. Each returns a list of problems; empty means it held.

use std::collections::{BTreeMap, BTreeSet};

use syncmax_chunker::{chunk_bytes, list_hash};
use syncmax_types::{Order, VersionVector, marked_dir};

use crate::world::{Row, World};

fn vv(r: &Row) -> VersionVector {
    VersionVector::from_pairs(r.version.iter().copied())
}

/// I2: the audit file systems saw no forbidden engine call.
pub fn never_destroy(w: &World) -> Vec<String> {
    w.devices
        .iter()
        .flat_map(|d| {
            d.fs.violations()
                .into_iter()
                .map(move |v| format!("I2 {}: {v:?}", d.name))
        })
        .collect()
}

/// I1: same files, same directories and same index everywhere, nothing pending, and each
/// index agrees with its disk.
pub fn converged(w: &World) -> Vec<String> {
    let mut out = Vec::new();
    let first = w.devices[0].fs.user_files();
    let hash0 = w.engine(0).status().unwrap().state_hash;
    for (i, d) in w.devices.iter().enumerate() {
        let files = d.fs.user_files();
        if files != first {
            let a: BTreeSet<_> = first.keys().collect();
            let b: BTreeSet<_> = files.keys().collect();
            for p in a.symmetric_difference(&b) {
                out.push(format!("I1 {p}: {}", describe(w, p)));
            }
            out.push(format!(
                "I1 {} files differ from d0: only d0 {:?}, only {} {:?}, same names {}",
                d.name,
                a.difference(&b).collect::<Vec<_>>(),
                d.name,
                b.difference(&a).collect::<Vec<_>>(),
                a == b
            ));
        }
        let (dirs0, dirs) = (w.devices[0].fs.user_dirs(), d.fs.user_dirs());
        if dirs != dirs0 {
            out.push(format!(
                "I1 {} directories differ from d0: {:?}",
                d.name,
                dirs.symmetric_difference(&dirs0).collect::<Vec<_>>()
            ));
        }
        let s = w.engine(i).status().unwrap();
        if s.state_hash != hash0 {
            out.push(format!("I1 {} index differs from d0", d.name));
        }
        if !s.idle || s.needs > 0 || s.in_flight > 0 || !s.held.is_empty() {
            out.push(format!(
                "I1 {} not settled: needs {} in_flight {} held {:?} rescan {}; {}",
                d.name,
                s.needs,
                s.in_flight,
                s.held,
                s.rescan,
                w.engine(i).describe()
            ));
        }
        if s.stopped.is_some() || s.guard_waiting.is_some() {
            out.push(format!("I1 {} stopped or guarded: {s:?}", d.name));
        }
        out.extend(index_matches_disk(w, i));
    }
    out
}

/// Each device's index entry for a path, for failure messages.
pub fn describe(w: &World, path: &str) -> String {
    (0..w.devices.len())
        .map(|d| match w.engine(d).index().get_file(path).unwrap() {
            Some(r) => format!(
                "{}: {:?} deleted={} hash={:02x}{:02x} source={:?}",
                w.devices[d].name,
                r.entry
                    .version
                    .pairs()
                    .iter()
                    .map(|(d, c)| (d.0[0], *c))
                    .collect::<Vec<_>>(),
                r.entry.deleted,
                r.entry.list_hash[0],
                r.entry.list_hash[1],
                r.source.map(|s| s.0[0])
            ),
            None => format!("{}: none", w.devices[d].name),
        })
        .chain(w.obs.rows.iter().filter(|r| r.path == path).map(|r| {
            format!(
                "row {:?} deleted={} hash={:02x}{:02x}{}",
                r.version
                    .iter()
                    .map(|(d, c)| (d.0[0], *c))
                    .collect::<Vec<_>>(),
                r.deleted,
                r.list_hash[0],
                r.list_hash[1],
                if w.obs.scanned.contains(r) {
                    " scanned"
                } else {
                    ""
                }
            )
        }))
        .collect::<Vec<_>>()
        .join("\n  ")
}

fn index_matches_disk(w: &World, d: usize) -> Vec<String> {
    let dev = &w.devices[d];
    let mut out = Vec::new();
    let mut disk: BTreeMap<String, [u8; 32]> = dev
        .fs
        .user_files()
        .into_iter()
        .map(|(p, data)| (p, list_hash(&chunk_bytes(&data, &w.key))))
        .collect();
    let dirs = dev.fs.user_dirs();
    w.engine(d)
        .index()
        .for_each_file(|r| {
            if r.entry.deleted {
                return;
            }
            // Stands for a directory, not for a file (D57).
            if let Some(dir) = marked_dir(&r.entry.path) {
                if !dirs.contains(dir) {
                    out.push(format!("I1 {} {dir} in index but not on disk", dev.name));
                }
                return;
            }
            match disk.remove(&r.entry.path) {
                Some(h) if h == r.entry.list_hash => {}
                Some(_) => out.push(format!(
                    "I1 {} {} content differs from index",
                    dev.name, r.entry.path
                )),
                None => out.push(format!(
                    "I1 {} {} in index but not on disk",
                    dev.name, r.entry.path
                )),
            }
        })
        .unwrap();
    for p in disk.keys() {
        out.push(format!("I1 {} {p} on disk but not in index", dev.name));
    }
    out
}

/// I5: every live file holds bytes some user wrote.
pub fn verified_content(w: &World) -> Vec<String> {
    let mut out = Vec::new();
    for d in &w.devices {
        for (p, data) in d.fs.user_files() {
            if !w.obs.written.contains(blake3::hash(&data).as_bytes()) {
                out.push(format!(
                    "I5 {} {p}: {} bytes no user wrote",
                    d.name,
                    data.len()
                ));
            }
        }
    }
    out
}

/// I3 and I4: no content a scan recorded disappears unless a user action
/// that saw it replaced it.
///
/// For each recorded live version R of content C, one of these must hold:
/// C is live at the end; a scanned version at R's path dominates R (a user
/// changed or deleted it knowingly); or R lost a conflict to different
/// content and C was kept in a conflict copy.
pub fn no_lost_edit(w: &World) -> Vec<String> {
    let live: BTreeSet<[u8; 32]> = w.devices[0]
        .fs
        .user_files()
        .values()
        .map(|data| list_hash(&chunk_bytes(data, &w.key)))
        .collect();
    let copies: BTreeSet<[u8; 32]> = w
        .obs
        .rows
        .iter()
        .filter(|r| !r.deleted && r.path.contains(" (conflict, "))
        .map(|r| r.list_hash)
        .collect();
    let mut by_path: BTreeMap<&str, Vec<&Row>> = BTreeMap::new();
    for r in &w.obs.rows {
        by_path.entry(&r.path).or_default().push(r);
    }
    let mut scanned_by_path: BTreeMap<&str, Vec<&Row>> = BTreeMap::new();
    for r in &w.obs.scanned {
        scanned_by_path.entry(&r.path).or_default().push(r);
    }
    let dirs = w.devices[0].fs.user_dirs();
    let mut out = Vec::new();
    for r in w.obs.rows.iter().filter(|r| !r.deleted) {
        let there = match marked_dir(&r.path) {
            // Or it gave way to a file of its name, or went with one it was
            // in that did.
            Some(dir) => {
                let ends = dir.match_indices('/').map(|(i, _)| i).chain([dir.len()]);
                let mut above = ends.map(|i| &dir[..i]);
                dirs.contains(dir) || above.any(|d| by_path.contains_key(d))
            }
            None => live.contains(&r.list_hash),
        };
        if there {
            continue;
        }
        let v = vv(r);
        let by_user = scanned_by_path
            .get(r.path.as_str())
            .is_some_and(|s| s.iter().any(|s| vv(s).compare(&v) == Order::Greater));
        if by_user {
            continue;
        }
        let lost_conflict = by_path[r.path.as_str()].iter().any(|m| {
            vv(m).compare(&v) == Order::Greater && !m.deleted && m.list_hash != r.list_hash
        }) && copies.contains(&r.list_hash);
        if !lost_conflict {
            out.push(format!(
                "I3 content of {} at {:?} vanished without a user action",
                r.path, r.version
            ));
        }
    }
    out
}

/// I8: a file removed from one device only (D47) is still on another one,
/// in the version everybody agrees on. For a settled world.
pub fn someone_has_it(w: &World) -> Vec<String> {
    let mut out = Vec::new();
    for (d, dev) in w.devices.iter().enumerate() {
        for path in w.away(d) {
            let mine = w.engine(d).index().get_file(&path).unwrap().unwrap().entry;
            let held = w.devices.iter().any(|o| {
                if let Some(dir) = marked_dir(&path) {
                    return o.fs.user_dirs().contains(dir);
                }
                o.fs.user_files()
                    .get(&path)
                    .is_some_and(|b| list_hash(&chunk_bytes(b, &w.key)) == mine.list_hash)
            });
            if !held {
                out.push(format!(
                    "I8 {path} was removed from {} and no device has it: {}",
                    dev.name,
                    describe(w, &path)
                ));
            }
            if dev.fs.user_files().contains_key(&path) {
                out.push(format!(
                    "I8 {path} is on {} but marked removed there",
                    dev.name
                ));
            }
        }
    }
    out
}

pub fn all(w: &World) -> Vec<String> {
    let mut out = never_destroy(w);
    out.extend(converged(w));
    out.extend(verified_content(w));
    out.extend(no_lost_edit(w));
    out.extend(w.obs.store.iter().cloned());
    out.extend(w.obs.away.iter().cloned());
    out
}
