//! The activity log (D60): each device logs what it records, whichever
//! way the change came, and a rename is one row on every device.

use syncmax_index::ActivityQuery;
use syncmax_sim::world::World;

const SECOND: i64 = 1_000_000_000;

fn settle(w: &mut World) {
    w.advance(SECOND);
    assert!(w.settle(false), "world did not settle");
}

/// Device `d`'s log, oldest first, as "<device that did it> <what>".
fn log(w: &World, d: usize) -> Vec<String> {
    let q = ActivityQuery {
        limit: 1000,
        ..Default::default()
    };
    let rows = w.engine(d).index().activity(&q).unwrap();
    let ids: Vec<_> = (0..w.devices.len())
        .map(|i| w.engine(i).config().device)
        .collect();
    rows.iter()
        .rev()
        .map(|r| {
            let by = ids.iter().position(|i| *i == r.origin).unwrap();
            let from = r.from_path.as_ref().map(|f| format!("{f} to "));
            format!("{by} {} {}{}", r.action, from.unwrap_or_default(), r.path)
        })
        .collect()
}

#[test]
fn every_device_logs_who_did_what() {
    let mut w = World::new(1, 2);
    for d in &mut w.devices {
        d.skew = 0;
    }
    w.advance(0);
    w.write(0, "a.txt", b"one");
    settle(&mut w);
    w.write(1, "a.txt", b"two, longer");
    settle(&mut w);
    let mv = [("a.txt".to_string(), "b.txt".to_string())];
    assert_eq!(w.move_items(0, &mv), Some(true));
    settle(&mut w);
    // Also one the app did not make, found by a scan.
    w.devices[1].fs.user_rename("b.txt", "c.txt");
    settle(&mut w);
    w.devices[0].fs.user_delete("c.txt");
    settle(&mut w);
    let want = [
        "0 added a.txt",
        "1 changed a.txt",
        "0 moved a.txt to b.txt",
        "1 moved b.txt to c.txt",
        "0 deleted c.txt",
    ];
    assert_eq!(log(&w, 0), want);
    assert_eq!(log(&w, 1), want);
    // Nothing new, nothing logged: also after a restart.
    w.restart(0);
    settle(&mut w);
    assert_eq!(log(&w, 0), want);
}

#[test]
fn a_restore_says_so_where_it_was_done() {
    let mut w = World::new(1, 2);
    w.write(0, "a.txt", b"one");
    settle(&mut w);
    w.devices[0].fs.user_delete("a.txt");
    settle(&mut w);
    let id = w.engine(1).history(None).unwrap()[0].id;
    w.app_call(1, |e, now| e.restore_over(id, now));
    settle(&mut w);
    assert_eq!(log(&w, 1).last().unwrap(), "1 restored a.txt");
    assert_eq!(log(&w, 0).last().unwrap(), "1 added a.txt");
}
