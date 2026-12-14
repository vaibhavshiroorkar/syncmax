//! Step 7 check (plan): two homes on loopback pair and sync through the
//! real `syncmax` binary: first sync, an edit each way, a delete that
//! lands in history.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_syncmax");
const LIMIT: Duration = Duration::from_secs(30);

fn free_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn cmd(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(BIN);
    c.arg("--home").arg(home).args(args);
    c
}

fn ok(home: &Path, args: &[&str]) -> String {
    let out = cmd(home, args).output().unwrap();
    assert!(
        out.status.success(),
        "syncmax {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// User files under `root`, by relative path with `/`.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(root).unwrap();
            if rel.starts_with(".syncmax") {
                continue;
            }
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                let key = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(key, std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < LIMIT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_7f4a_7c15u64 ^ seed;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

struct Daemon(Child);

impl Daemon {
    fn start(home: &Path) -> Self {
        let child = cmd(home, &["run", "--stop-on-stdin-close"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        Self(child)
    }

    /// Close stdin and wait for a clean exit.
    fn stop(mut self) {
        drop(self.0.stdin.take());
        let start = Instant::now();
        loop {
            if let Some(s) = self.0.try_wait().unwrap() {
                assert!(s.success(), "daemon exited with {s}");
                return;
            }
            assert!(start.elapsed() < LIMIT, "daemon did not stop");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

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

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(files_in(&p));
        } else {
            out.push(p);
        }
    }
    out
}
