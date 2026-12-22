//! History settings (D31, docs/plans/folder-options.md 3c): how long and
//! how much this device keeps, and "empty history". Pruning only ever
//! removes kept versions, never a user file, and every version it keeps
//! stays restorable, through crashes too.

use syncmax_engine::{Error, HistorySettings, MIN_KEEP};
use syncmax_sim::check;
use syncmax_sim::world::{Call, World};

const T0: i64 = 1_797_244_325_000_000_000; // 2026-12-14 10:32:05 UTC
const DAY: i64 = 24 * 3600 * 1_000_000_000;
const SECOND: i64 = 1_000_000_000;

fn world(devices: usize) -> World {
    let mut w = World::new(1, devices);
    for d in &mut w.devices {
        d.skew = 0;
    }
    w.now = T0;
    w.advance(0);
    w
}

fn noise(seed: u8, len: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_7f4a_7c15u64 ^ u64::from(seed);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

fn settle(w: &mut World) {
    assert!(w.settle(false), "world did not settle");
}

fn history_holds(w: &World, d: usize, data: &[u8]) -> bool {
    w.devices[d]
        .fs
        .all_files()
        .iter()
        .any(|(p, v)| p.starts_with(".syncmax/history/") && v == data)
}

/// Every version history lists still has its stored file: a listed
/// version can always be restored.
fn listed_versions_exist(w: &World, d: usize) {
    let all = w.devices[d].fs.all_files();
    for row in w.engine(d).history(None).unwrap() {
        assert!(
            all.contains_key(&row.stored),
            "{} is listed but gone",
            row.stored
        );
    }
}

fn assert_clean(w: &World) {
    let problems = check::all(w);
    assert!(problems.is_empty(), "{problems:#?}");
}

fn prune(w: &mut World, d: usize) -> usize {
    match w.call(d, |e, now| e.prune_history(now)) {
        Call::Done(n) => n,
        Call::Crashed => panic!("no crash was armed"),
    }
}

fn set(w: &mut World, d: usize, s: HistorySettings) -> usize {
    match w.call(d, |e, now| e.set_history_settings(s, now)) {
        Call::Done(n) => n,
        Call::Crashed => panic!("no crash was armed"),
    }
}

/// Device 0 writes `versions` in turn to "x", a second apart; device 1
/// keeps every replaced one.
fn replaced(w: &mut World, versions: &[&[u8]]) {
    for v in versions {
        w.write(0, "x", v);
        settle(w);
        w.advance(SECOND);
    }
}

#[test]
fn rule_2_history_keeps_30_days_by_default() {
    let mut w = world(2);
    replaced(&mut w, &[b"version one", b"version two, longer"]);
    assert_eq!(w.engine(1).history_settings(), HistorySettings::default());
    assert_eq!(HistorySettings::default().keep_days, Some(30));
    w.advance(29 * DAY);
    assert_eq!(prune(&mut w, 1), 0);
    assert!(history_holds(&w, 1, b"version one"));
    w.advance(2 * DAY);
    assert_eq!(prune(&mut w, 1), 1);
    assert!(!history_holds(&w, 1, b"version one"));
    assert!(w.engine(1).history(None).unwrap().is_empty());
    assert_eq!(w.devices[1].fs.user_files()["x"], b"version two, longer");
    assert_clean(&w);
}

#[test]
fn rule_2_history_keeps_the_chosen_days_on_this_device_only() {
    let mut w = world(2);
    replaced(&mut w, &[b"version one", b"version two, longer"]);
    let week = HistorySettings {
        keep_days: Some(7),
        max_bytes: None,
    };
    assert_eq!(set(&mut w, 1, week), 0);
    assert_eq!(w.engine(1).history_settings(), week);
    assert_eq!(w.engine(0).history_settings(), HistorySettings::default());
    w.advance(6 * DAY);
    assert_eq!(prune(&mut w, 1), 0);
    w.advance(2 * DAY);
    assert_eq!(prune(&mut w, 1), 1);
    assert!(!history_holds(&w, 1, b"version one"));
    // The setting survives a restart.
    w.restart(1);
    assert_eq!(w.engine(1).history_settings(), week);
    assert_clean(&w);
}

#[test]
fn rule_2_history_kept_forever_is_never_pruned_by_age() {
    let mut w = world(2);
    replaced(&mut w, &[b"version one", b"version two, longer"]);
    set(
        &mut w,
        1,
        HistorySettings {
            keep_days: None,
            max_bytes: None,
        },
    );
    w.advance(400 * DAY);
    assert_eq!(prune(&mut w, 1), 0);
    assert!(history_holds(&w, 1, b"version one"));
    // A huge number of days (from the CLI) means about forever too.
    let huge = HistorySettings {
        keep_days: Some(u32::MAX),
        max_bytes: None,
    };
    assert_eq!(set(&mut w, 1, huge), 0);
    assert!(history_holds(&w, 1, b"version one"));
    assert_clean(&w);
}

#[test]
fn rule_2_a_size_limit_prunes_oldest_first_and_keeps_the_last_day() {
    let mut w = world(2);
    let v: Vec<Vec<u8>> = (1..=4).map(|s| noise(s, 1000)).collect();
    replaced(&mut w, &[&v[0], &v[1], &v[2]]);
    w.advance(2 * DAY);
    replaced(&mut w, &[&v[3]]);
    // History on device 1: v0 and v1 (two days old), v2 (just now).
    assert_eq!(w.engine(1).history(None).unwrap().len(), 3);
    let limit = |bytes| HistorySettings {
        keep_days: Some(30),
        max_bytes: Some(bytes),
    };
    assert_eq!(set(&mut w, 1, limit(1500)), 2);
    assert!(!history_holds(&w, 1, &v[0]) && !history_holds(&w, 1, &v[1]));
    assert!(history_holds(&w, 1, &v[2]));
    // A version younger than a day stays, even over the limit.
    assert_eq!(set(&mut w, 1, limit(10)), 0);
    assert!(history_holds(&w, 1, &v[2]));
    w.advance(MIN_KEEP);
    assert_eq!(prune(&mut w, 1), 1);
    assert!(w.engine(1).history(None).unwrap().is_empty());
    assert_eq!(w.devices[1].fs.user_files()["x"], v[3]);
    listed_versions_exist(&w, 1);
    assert_clean(&w);
}

#[test]
fn rule_2_empty_history_removes_kept_versions_and_no_user_file() {
    let mut w = world(2);
    replaced(&mut w, &[b"version one", b"version two, longer"]);
    w.write(0, "y", b"deleted later");
    settle(&mut w);
    w.devices[0].fs.user_delete("y");
    settle(&mut w);
    let before = w.devices[1].fs.user_files();
    assert_eq!(w.engine(1).history(None).unwrap().len(), 2);
    let n = match w.call(1, |e, _| e.empty_history()) {
        Call::Done(n) => n,
        Call::Crashed => panic!("no crash was armed"),
    };
    assert_eq!(n, 2);
    assert!(w.engine(1).history(None).unwrap().is_empty());
    assert!(!history_holds(&w, 1, b"version one"));
    assert!(!history_holds(&w, 1, b"deleted later"));
    assert_eq!(w.devices[1].fs.user_files(), before);
    // Sync goes on as before.
    w.write(0, "z", b"after");
    settle(&mut w);
    assert_eq!(w.devices[1].fs.user_files()["z"], b"after");
    assert_clean(&w);
}

#[test]
fn history_settings_out_of_range_are_refused() {
    let mut w = world(1);
    for bad in [
        HistorySettings {
            keep_days: Some(0),
            max_bytes: None,
        },
        HistorySettings {
            keep_days: Some(30),
            max_bytes: Some(0),
        },
    ] {
        let now = w.clock(0);
        assert!(matches!(
            w.engine_mut(0).set_history_settings(bad, now),
            Err(Error::Refused(_))
        ));
    }
    assert_eq!(w.engine(0).history_settings(), HistorySettings::default());
}

#[test]
fn crash_at_any_point_of_emptying_history_recovers() {
    for after in 1..30 {
        let mut w = world(2);
        replaced(&mut w, &[b"one", b"two", b"three", b"four"]);
        w.devices[1].fs.arm_crash(after);
        if let Call::Crashed = w.call(1, |e, _| e.empty_history()) {
            listed_versions_exist(&w, 1);
            let Call::Done(_) = w.call(1, |e, _| e.empty_history()) else {
                panic!("crashed twice");
            };
        }
        assert!(
            w.engine(1).history(None).unwrap().is_empty(),
            "after {after}"
        );
        assert_eq!(w.devices[1].fs.user_files()["x"], b"four");
        settle(&mut w);
        let problems = check::all(&w);
        assert!(problems.is_empty(), "crash after {after}: {problems:#?}");
    }
}

/// Rule 6: with the folder or its marker gone (an unplugged drive), its
/// kept versions cannot be seen, so nothing may drop them from the list.
#[test]
fn rule_6_a_missing_folder_prunes_nothing() {
    let mut w = world(2);
    replaced(&mut w, &[b"version one", b"version two, longer"]);
    w.devices[1].fs.user_delete(".syncmax/folder-id");
    w.advance(31 * DAY);
    assert_eq!(prune(&mut w, 1), 0);
    assert_eq!(w.engine(1).history(None).unwrap().len(), 1);
    assert!(history_holds(&w, 1, b"version one"));
    let now = w.clock(1);
    assert!(matches!(
        w.engine_mut(1).empty_history(),
        Err(Error::Refused(_))
    ));
    assert!(matches!(
        w.engine_mut(1).set_history_settings(
            HistorySettings {
                keep_days: Some(1),
                max_bytes: None
            },
            now
        ),
        Ok(0)
    ));
    assert!(history_holds(&w, 1, b"version one"));
}
