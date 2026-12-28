//! What to do with a remote version, given the local one: the conflict rules
//! of ARCHITECTURE ("Never lose a file", rules 3 and 4) as a pure function.
//!
//! Concurrent versions with the same content merge to `merge(local,
//! remote)`, the same on every device. When a resolution picks one side's
//! content over different content, the resolving device adds an edit of its
//! own on top (`bumped`): a merge alone can collide. The simulator found
//! (seed 1, 3 devices) that a tombstone pair and an edit-beats-delete pair
//! can merge to the same vector with different content, which split devices
//! for good. Devices that resolve the same pair then hold two versions with
//! the same content, which merge without another conflict.

use std::collections::BTreeMap;

use syncmax_types::{DeviceId, Entry, Order, VersionVector, time::utc_parts};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The local version already contains the remote one.
    Ignore,
    /// Record this entry; the local bytes stay as they are.
    Meta(Entry),
    /// Record this newer version of a file removed from this device (D47),
    /// without its bytes. [`decide`] never plans it.
    Note(Entry),
    /// Move the local file to history, then record this tombstone.
    Delete(Entry),
    /// Fetch the remote bytes into the path and record `entry`. If `copy` is
    /// set, the local file first moves to that conflict copy (it lost);
    /// otherwise a local file there goes to history first.
    Write { entry: Entry, copy: Option<Entry> },
    /// The local file wins: fetch the remote bytes into the conflict copy
    /// `copy`, and record `keep` (local bytes, merged version) at the path.
    CopyRemote { copy: Entry, keep: Entry },
}

/// Who wins a concurrent edit: the later mtime, ties to the larger device id.
fn remote_wins(local: &Entry, remote: &Entry) -> bool {
    (remote.mtime, remote.origin) > (local.mtime, local.origin)
}

/// `dir/x.txt` -> `dir/x (conflict, d0, 2026-12-14 1032).txt`, in UTC.
pub fn conflict_name(path: &str, device: &str, mtime: i64) -> String {
    let (dir, name) = match path.rsplit_once('/') {
        Some((d, n)) => (Some(d), n),
        None => (None, path),
    };
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let (y, mo, d, h, mi, _) = utc_parts(mtime);
    let file = format!("{stem} (conflict, {device}, {y:04}-{mo:02}-{d:02} {h:02}{mi:02}){ext}");
    match dir {
        Some(dir) => format!("{dir}/{file}"),
        None => file,
    }
}

const MARK: &str = " (conflict, ";

/// The original path and the device named in a conflict copy's path: the
/// inverse of [`conflict_name`]. Also takes a copy numbered because its
/// name was taken (`x (conflict, d0, 2026-12-14 1032) 2.txt`). The date
/// anchors the parse, so a device name may hold commas or brackets. None
/// for any other path.
pub fn parse_conflict_name(path: &str) -> Option<(String, String)> {
    let (dir, name) = match path.rsplit_once('/') {
        Some((d, n)) => (Some(d), n),
        None => (None, path),
    };
    let at = name.rfind(MARK)?;
    let stem = &name[..at];
    let rest = &name[at + MARK.len()..];
    // `<device>, yyyy-mm-dd hhmm)`: the first `)` that ends a date.
    let close = rest
        .match_indices(')')
        .map(|(i, _)| i)
        .find(|&i| i >= 17 && is_date_tail(&rest[i - 17..i]))?;
    let device = &rest[..close - 17];
    let ext = numbered_tail(&rest[close + 1..])?;
    if stem.is_empty() || device.is_empty() {
        return None;
    }
    let file = format!("{stem}{ext}");
    let original = match dir {
        Some(dir) => format!("{dir}/{file}"),
        None => file,
    };
    Some((original, device.to_string()))
}

/// `, yyyy-mm-dd hhmm` as `conflict_name` writes it.
fn is_date_tail(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = [2, 3, 4, 5, 7, 8, 10, 11, 13, 14, 15, 16];
    b.len() == 17
        && b[0] == b','
        && b[1] == b' '
        && b[6] == b'-'
        && b[9] == b'-'
        && b[12] == b' '
        && digits.iter().all(|&i| b[i].is_ascii_digit())
}

/// What follows the `)`: an extension, maybe after a copy number. Returns
/// the extension.
fn numbered_tail(tail: &str) -> Option<&str> {
    let ext = match tail.strip_prefix(' ') {
        Some(t) => {
            let n = t.bytes().take_while(u8::is_ascii_digit).count();
            if n == 0 {
                return None;
            }
            &t[n..]
        }
        None => tail,
    };
    (ext.is_empty() || ext.starts_with('.')).then_some(ext)
}

pub struct Ctx<'a> {
    pub me: DeviceId,
    pub names: &'a BTreeMap<DeviceId, String>,
}

impl Ctx<'_> {
    fn name_of(&self, d: &DeviceId) -> String {
        self.names.get(d).cloned().unwrap_or_else(|| d.short())
    }

    /// The conflict copy of `loser`, as a new local version. `existing` is
    /// whatever the index holds at the copy path, so the copy dominates a
    /// stale tombstone there.
    pub fn copy_of(&self, loser: &Entry, existing: Option<&VersionVector>) -> Entry {
        let base = existing.cloned().unwrap_or_default();
        Entry {
            path: conflict_name(&loser.path, &self.name_of(&loser.origin), loser.mtime),
            version: base.bumped(self.me),
            origin: self.me,
            ..loser.clone()
        }
    }
}

/// The plan for a remote version. `copy_version` looks up the index entry at
/// a conflict-copy path.
pub fn decide<E>(
    ctx: &Ctx,
    local: Option<&Entry>,
    remote: &Entry,
    copy_version: impl Fn(&str) -> Result<Option<VersionVector>, E>,
) -> Result<Action, E> {
    decide_inner(ctx, local, remote, copy_version)
}

fn decide_inner<E>(
    ctx: &Ctx,
    local: Option<&Entry>,
    remote: &Entry,
    copy_version: impl Fn(&str) -> Result<Option<VersionVector>, E>,
) -> Result<Action, E> {
    let Some(local) = local else {
        return Ok(if remote.deleted {
            Action::Meta(remote.clone())
        } else {
            Action::Write {
                entry: remote.clone(),
                copy: None,
            }
        });
    };
    let order = remote.version.compare(&local.version);
    if matches!(order, Order::Equal | Order::Less) {
        return Ok(Action::Ignore);
    }
    let concurrent = order == Order::Concurrent;
    let merged = |winner: &Entry| Entry {
        version: local.version.merged(&remote.version),
        ..winner.clone()
    };
    // A resolution that drops one side's content is a new event.
    let resolved = |winner: &Entry| Entry {
        version: local.version.merged(&remote.version).bumped(ctx.me),
        ..winner.clone()
    };
    if remote.same_content(local) {
        // Same bytes (or both deleted): no conflict, just agree on a version.
        let winner = if remote_wins(local, remote) {
            remote
        } else {
            local
        };
        return Ok(Action::Meta(if concurrent {
            merged(winner)
        } else {
            remote.clone()
        }));
    }
    if !concurrent {
        // The remote version has seen ours: it replaces it.
        return Ok(if remote.deleted {
            Action::Delete(remote.clone())
        } else {
            Action::Write {
                entry: remote.clone(),
                copy: None,
            }
        });
    }
    // Concurrent and different. Rule 3: an edit beats a delete.
    if remote.deleted {
        return Ok(Action::Meta(resolved(local)));
    }
    if local.deleted {
        return Ok(Action::Write {
            entry: resolved(remote),
            copy: None,
        });
    }
    // Rule 4: both edited. Keep both; the later mtime keeps the path.
    if remote_wins(local, remote) {
        let copy = ctx.copy_of(local, copy_version(&conflict_path(ctx, local))?.as_ref());
        Ok(Action::Write {
            entry: resolved(remote),
            copy: Some(copy),
        })
    } else {
        let copy = ctx.copy_of(remote, copy_version(&conflict_path(ctx, remote))?.as_ref());
        Ok(Action::CopyRemote {
            copy,
            keep: resolved(local),
        })
    }
}

fn conflict_path(ctx: &Ctx, loser: &Entry) -> String {
    conflict_name(&loser.path, &ctx.name_of(&loser.origin), loser.mtime)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: DeviceId = DeviceId([1; 32]);
    const B: DeviceId = DeviceId([2; 32]);

    fn entry(path: &str, v: &[(DeviceId, u64)], content: u8, deleted: bool, mtime: i64) -> Entry {
        Entry {
            path: path.into(),
            size: if deleted { 0 } else { 10 },
            mtime,
            version: VersionVector::from_pairs(v.iter().copied()),
            deleted,
            origin: v.last().unwrap().0,
            list_hash: [if deleted { 0 } else { content }; 32],
            chunk_count: u32::from(!deleted),
        }
    }

    fn run(local: Option<&Entry>, remote: &Entry) -> Action {
        let names = BTreeMap::from([(A, "laptop".to_string())]);
        decide(
            &Ctx {
                me: B,
                names: &names,
            },
            local,
            remote,
            |_| Ok::<_, ()>(None),
        )
        .unwrap()
    }

    #[test]
    fn newer_remote_replaces_and_stale_is_ignored() {
        let old = entry("x", &[(A, 1)], 1, false, 0);
        let new = entry("x", &[(A, 2)], 2, false, 0);
        assert_eq!(
            run(Some(&old), &new),
            Action::Write {
                entry: new.clone(),
                copy: None
            }
        );
        assert_eq!(run(Some(&new), &old), Action::Ignore);
        let gone = entry("x", &[(A, 3)], 0, true, 0);
        assert_eq!(run(Some(&new), &gone), Action::Delete(gone.clone()));
    }

    #[test]
    fn edit_beats_concurrent_delete_both_ways() {
        let edit = entry("x", &[(A, 1), (B, 1)], 5, false, 0);
        let del = entry("x", &[(A, 2)], 0, true, 0);
        let m = edit.version.merged(&del.version).bumped(B);
        assert_eq!(
            run(Some(&edit), &del),
            Action::Meta(Entry {
                version: m.clone(),
                ..edit.clone()
            })
        );
        assert_eq!(
            run(Some(&del), &edit),
            Action::Write {
                entry: Entry { version: m, ..edit },
                copy: None
            }
        );
    }

    #[test]
    fn concurrent_edits_keep_both_with_later_mtime_at_path() {
        let mine = entry("d/x.txt", &[(A, 1), (B, 1)], 5, false, 100);
        let theirs = entry("d/x.txt", &[(A, 2)], 6, false, 1_797_244_325_000_000_000);
        match run(Some(&mine), &theirs) {
            Action::Write {
                entry,
                copy: Some(copy),
            } => {
                assert_eq!(entry.list_hash, theirs.list_hash);
                assert_eq!(copy.list_hash, mine.list_hash);
                assert_eq!(copy.path, "d/x (conflict, 0202020, 1970-01-01 0000).txt");
            }
            other => panic!("{other:?}"),
        }
        match run(Some(&theirs), &mine) {
            Action::CopyRemote { copy, keep } => {
                assert_eq!(keep.list_hash, theirs.list_hash);
                assert_eq!(copy.list_hash, mine.list_hash);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn same_content_needs_no_copy() {
        let a = entry("x", &[(A, 1)], 5, false, 1);
        let b = entry("x", &[(B, 1)], 5, false, 2);
        match run(Some(&a), &b) {
            Action::Meta(e) => assert_eq!(e.version, a.version.merged(&b.version)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn conflict_names() {
        let t = 1_797_244_325_000_000_000;
        assert_eq!(
            conflict_name("a/b.tar.gz", "P9", t),
            "a/b.tar (conflict, P9, 2026-12-14 1032).gz"
        );
        assert_eq!(
            conflict_name(".bashrc", "P9", t),
            ".bashrc (conflict, P9, 2026-12-14 1032)"
        );
        assert_eq!(
            conflict_name("README", "P9", t),
            "README (conflict, P9, 2026-12-14 1032)"
        );
    }

    #[test]
    fn conflict_names_parse_back() {
        let t = 1_797_244_325_000_000_000;
        for (path, device) in [
            ("a/b.tar.gz", "P9"),
            (".bashrc", "P9"),
            ("README", "Pixel 9, (work)"),
            ("d/x.txt", "d0"),
        ] {
            let copy = conflict_name(path, device, t);
            assert_eq!(
                parse_conflict_name(&copy),
                Some((path.to_string(), device.to_string())),
                "{copy}"
            );
        }
        // Numbered because the copy's name was taken (apply::numbered).
        assert_eq!(
            parse_conflict_name("d/x (conflict, d0, 2026-12-14 1032) 2.txt"),
            Some(("d/x.txt".to_string(), "d0".to_string()))
        );
        for other in [
            "d/x.txt",
            "d (conflict, d0, 2026-12-14 1032)/x.txt",
            "x (conflict, d0, someday).txt",
            "x (conflict, d0, 2026-12-14 1032)tail",
            " (conflict, d0, 2026-12-14 1032).txt",
            "x (conflict, , 2026-12-14 1032).txt",
        ] {
            assert_eq!(parse_conflict_name(other), None, "{other}");
        }
    }
}
