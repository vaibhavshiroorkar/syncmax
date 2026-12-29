//! A folder with nothing it can do leaves the disk alone. The daemon polls
//! every 50 ms, so on a phone one read per poll is a read all day long.

use syncmax_sim::check;
use syncmax_sim::world::World;

const POLLS: usize = 20;

fn world() -> World {
    let mut w = World::new(1, 2);
    for d in &mut w.devices {
        d.skew = 0;
    }
    w
}

fn data(seed: u8) -> Vec<u8> {
    (0..5_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8 ^ seed)
        .collect()
}

/// Disk calls of device `d` over [`POLLS`] polls.
fn calls_while_polling(w: &mut World, d: usize) -> u64 {
    let before = w.devices[d].fs.calls();
    for _ in 0..POLLS {
        w.poll(d);
    }
    w.devices[d].fs.calls() - before
}

fn settle(w: &mut World) {
    assert!(w.settle(false), "did not settle");
    let problems = check::all(w);
    assert!(problems.is_empty(), "{problems:#?}");
}

/// Device 1 knows of `n` new files and their chunk lists, and device 0 goes
/// away before it sends any of the bytes.
fn files_waiting_for_an_absent_device(n: u8) -> World {
    let mut w = world();
    settle(&mut w);
    for i in 0..n {
        w.write(0, &format!("f{i}"), &data(i));
    }
    w.scan(0);
    for _ in 0..50 {
        w.poll(0);
        while w.deliver(0, 1) {}
        w.poll(1);
        if w.engine(1).status().unwrap().in_flight == usize::from(n) {
            w.set_link(0, 1, false);
            assert_eq!(w.engine(1).status().unwrap().needs, u64::from(n));
            return w;
        }
        while w.deliver(1, 0) {}
    }
    panic!("the files never got ready to fetch");
}

#[test]
fn an_idle_folder_does_not_touch_the_disk() {
    let mut w = world();
    for i in 0..3 {
        w.write(0, &format!("f{i}"), &data(i));
    }
    settle(&mut w);
    for d in 0..2 {
        assert_eq!(calls_while_polling(&mut w, d), 0, "device {d}");
    }
}

#[test]
fn files_waiting_for_an_absent_device_do_not_touch_the_disk() {
    let mut w = files_waiting_for_an_absent_device(5);
    // One look for local copies of the bytes is needed; a second is waste.
    w.poll(1);
    assert_eq!(calls_while_polling(&mut w, 1), 0);
    settle(&mut w);
    assert_eq!(w.devices[1].fs.user_files().len(), 5);
}

#[test]
fn a_waiting_file_is_built_once_its_bytes_turn_up_here() {
    let mut w = files_waiting_for_an_absent_device(2);
    calls_while_polling(&mut w, 1);
    w.write(1, "my own copy", &data(1));
    w.scan(1);
    w.poll(1);
    let files = w.devices[1].fs.user_files();
    assert_eq!(files.get("f1"), Some(&data(1)), "its device is still away");
    assert!(!files.contains_key("f0"));
    settle(&mut w);
}

/// Rule 6, with the marker lost after the last scan: what arrives next must
/// not be applied, though nothing has looked at the folder since.
#[test]
fn rule_6_holds_for_changes_that_arrive_after_the_marker_is_lost() {
    let mut w = world();
    for i in 0..3 {
        w.write(0, &format!("f{i}"), &data(i));
    }
    settle(&mut w);
    w.poll(1);
    w.devices[1].fs.user_delete(".syncmax/folder-id");
    let before = w.devices[1].fs.all_files();
    w.advance(1_000_000_000);
    w.devices[0].fs.user_delete("f0");
    w.write(0, "f1", &data(100));
    w.write(0, "new", &data(101));
    w.scan(0);
    for _ in 0..POLLS {
        for d in 0..2 {
            w.poll(d);
            while w.deliver(d, 1 - d) {}
        }
    }
    assert!(w.engine(1).status().unwrap().needs > 0, "nothing arrived");
    assert_eq!(w.devices[1].fs.all_files(), before, "nothing may change");
    assert!(w.engine(1).status().unwrap().stopped.is_some());
}

/// The same with the bytes already on their way: a finished download must
/// not be moved into a folder that lost its marker meanwhile.
#[test]
fn rule_6_holds_for_a_download_that_ends_after_the_marker_is_lost() {
    let mut w = world();
    settle(&mut w);
    w.write(0, "new", &data(1));
    w.scan(0);
    while w.engine(1).status().unwrap().in_flight == 0 {
        w.poll(0);
        while w.deliver(0, 1) {}
        w.poll(1);
        if w.engine(1).status().unwrap().in_flight == 0 {
            while w.deliver(1, 0) {}
        }
    }
    while w.deliver(1, 0) {}
    w.devices[1].fs.user_delete(".syncmax/folder-id");
    while w.deliver(0, 1) {}
    for _ in 0..POLLS {
        w.poll(1);
    }
    assert!(w.devices[1].fs.user_files().is_empty());
    assert!(w.engine(1).status().unwrap().stopped.is_some());
}
