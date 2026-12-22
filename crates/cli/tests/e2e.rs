//! Step 7 check (plan): two homes on loopback pair and sync through the
//! real `syncmax` binary: first sync, an edit each way, a delete that
//! lands in history.

mod common;

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::Stdio;

use common::{Daemon, cmd, files, files_in, free_port, noise, ok, wait_until};

#[test]
fn two_homes_pair_and_sync_on_loopback() {
    let tmp = std::env::temp_dir().join(format!("syncmax-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (home_a, home_b) = (tmp.join("home-a"), tmp.join("home-b"));
    let (dir_a, dir_b): (PathBuf, PathBuf) = (tmp.join("a"), tmp.join("b"));
    std::fs::create_dir_all(dir_a.join("sub")).unwrap();
    std::fs::write(dir_a.join("a.txt"), b"hello").unwrap();
    std::fs::write(dir_a.join("sub/big.bin"), noise(1, 400_000)).unwrap();

    for (home, name) in [(&home_a, "desk"), (&home_b, "laptop")] {
        let listen = format!("127.0.0.1:{}", free_port());
        ok(home, &["init", "--name", name, "--listen", &listen]);
    }
    ok(
        &home_a,
        &["folder", "add", dir_a.to_str().unwrap(), "--name", "docs"],
    );

    let mut listener = cmd(
        &home_b,
        &["pair", "listen", "--path", dir_b.to_str().unwrap()],
    )
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    let mut code = String::new();
    BufReader::new(listener.stdout.as_mut().unwrap())
        .read_line(&mut code)
        .unwrap();
    assert!(code.starts_with("syncmax:"), "code line: {code:?}");
    ok(&home_a, &["pair", "dial", code.trim()]);
    let out = listener.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let a = Daemon::start(&home_a);
    let b = Daemon::start(&home_b);
    wait_until("first sync", || files(&dir_b) == files(&dir_a));

    std::fs::write(dir_b.join("a.txt"), b"hello from b").unwrap();
    wait_until("edit on b reaches a", || {
        std::fs::read(dir_a.join("a.txt")).ok().as_deref() == Some(&b"hello from b"[..])
    });

    let big = std::fs::read(dir_a.join("sub/big.bin")).unwrap();
    std::fs::remove_file(dir_a.join("sub/big.bin")).unwrap();
    wait_until("delete reaches b", || !dir_b.join("sub/big.bin").exists());
    let kept = files_in(&dir_b.join(".syncmax/history"))
        .into_iter()
        .any(|p| std::fs::read(p).unwrap() == big);
    assert!(kept, "b keeps the deleted file in history");

    // b goes away; a edits; b comes back and catches up (reconnect).
    b.stop();
    std::fs::write(dir_a.join("while-away.txt"), b"news").unwrap();
    let b = Daemon::start(&home_b);
    wait_until("b catches up after a restart", || {
        files(&dir_b) == files(&dir_a)
    });

    let status = ok(&home_a, &["status"]);
    assert!(status.contains("\"idle\""), "{status}");
    a.stop();
    b.stop();

    // With the daemons stopped: list b's history and restore the delete.
    let list = ok(&home_b, &["history", "list"]);
    let line = list
        .lines()
        .find(|l| l.contains("sub/big.bin"))
        .unwrap_or_else(|| panic!("no history line for big.bin in {list}"));
    let id = line.split_whitespace().next().unwrap();
    ok(&home_b, &["history", "restore", id]);
    assert_eq!(std::fs::read(dir_b.join("sub/big.bin")).unwrap(), big);
    std::fs::remove_dir_all(&tmp).unwrap();
}

/// Pair in the other direction (`pair/2`): the device showing the code
/// shares its folder, and the dialer receives it.
#[test]
fn a_code_that_shares_a_folder_pairs_and_syncs() {
    let tmp = std::env::temp_dir().join(format!("syncmax-e2e-give-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (home_pc, home_phone) = (tmp.join("home-pc"), tmp.join("home-phone"));
    let (dir_pc, dir_phone) = (tmp.join("pc"), tmp.join("phone"));
    std::fs::create_dir_all(&dir_pc).unwrap();
    std::fs::write(dir_pc.join("from-pc.txt"), b"pc").unwrap();
    for (home, name) in [(&home_pc, "pc"), (&home_phone, "phone")] {
        let listen = format!("127.0.0.1:{}", free_port());
        ok(home, &["init", "--name", name, "--listen", &listen]);
    }
    ok(&home_pc, &["folder", "add", dir_pc.to_str().unwrap()]);
    let mut listener = cmd(&home_pc, &["pair", "listen"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut code = String::new();
    BufReader::new(listener.stdout.as_mut().unwrap())
        .read_line(&mut code)
        .unwrap();
    assert!(code.trim().ends_with("/give"), "code line: {code:?}");
    let out = cmd(&home_phone, &["pair", "dial", code.trim()])
        .output()
        .unwrap();
    assert!(!out.status.success(), "a code that shares needs --path");
    // The listener's one attempt was not used up: the dialer stopped first.
    ok(
        &home_phone,
        &[
            "pair",
            "dial",
            code.trim(),
            "--path",
            dir_phone.to_str().unwrap(),
        ],
    );
    let out = listener.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let pc = Daemon::start(&home_pc);
    let phone = Daemon::start(&home_phone);
    wait_until("first sync to the phone", || {
        files(&dir_phone) == files(&dir_pc)
    });
    std::fs::write(dir_phone.join("from-phone.txt"), b"phone").unwrap();
    wait_until("phone file reaches the pc", || {
        dir_pc.join("from-phone.txt").exists()
    });
    pc.stop();
    phone.stop();
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn direction_backup_keeps_a_deleted_photo_and_never_sends_local_files() {
    let tmp = common::temp("direction");
    let (phone, pc, src, dst) = common::paired(&tmp);
    ok(&phone, &["folder", "direction", "send-only"]);
    ok(&pc, &["folder", "direction", "backup"]);
    std::fs::write(src.join("photo"), b"from phone").unwrap();
    std::fs::write(dst.join("private"), b"local").unwrap();
    let a = Daemon::start(&phone);
    let b = Daemon::start(&pc);
    wait_until("photo reaches backup", || dst.join("photo").is_file());
    std::fs::remove_file(src.join("photo")).unwrap();
    wait_until("backup records the delete", || {
        let s = ok(&pc, &["status"]);
        s.contains("\"not_applied\": 1") && s.contains("\"not_sent\": 1")
    });
    b.stop();
    a.stop();
    assert_eq!(std::fs::read(dst.join("photo")).unwrap(), b"from phone");
    assert!(ok(&phone, &["folder", "direction"]).contains("0 skipped"));
    assert!(files(&src).is_empty());
    ok(&pc, &["folder", "undo-local", "--confirm"]);
    assert!(!dst.join("private").exists());
    assert!(ok(&pc, &["history", "list"]).contains("private"));
    assert!(dst.join("photo").exists());
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn folder_ignore_lists_adds_removes_and_refuses_a_bad_pattern() {
    let tmp = common::temp("ignore");
    let (phone, _pc, src, _dst) = common::paired(&tmp);
    std::fs::write(src.join("a.tmp"), b"scratch").unwrap();
    assert!(ok(&phone, &["folder", "ignore"]).contains("system files skipped: on"));
    let out = ok(&phone, &["folder", "ignore", "add", "*.tmp"]);
    assert!(
        out.contains("  *.tmp") && out.contains("1 item(s) left out"),
        "{out}"
    );
    let bad = common::cmd(&phone, &["folder", "ignore", "add", "[z-a"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("[z-a"));
    let out = ok(&phone, &["folder", "ignore", "defaults", "off"]);
    assert!(
        out.contains("skipped: off") && out.contains("*.tmp"),
        "{out}"
    );
    let out = ok(&phone, &["folder", "ignore", "remove", "*.tmp"]);
    assert!(!out.contains("*.tmp"), "{out}");
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn free_ports_are_never_handed_out_twice() {
    let ports: Vec<u16> = (0..300).map(|_| free_port()).collect();
    let unique: std::collections::BTreeSet<_> = ports.iter().collect();
    assert_eq!(unique.len(), ports.len());
}
