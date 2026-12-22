//! Helpers shared by the CLI's end-to-end tests: run the real `syncmax`
//! binary against temporary homes.
#![allow(dead_code)] // each test file uses its own subset

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const BIN: &str = env!("CARGO_BIN_EXE_syncmax");
pub const LIMIT: Duration = Duration::from_secs(30);

/// A port no other device in this test run was given. Binding port 0
/// and closing the socket can return the same port twice, and tests run
/// in parallel: two devices with one port then fail with "bind: Failed
/// to bind sockets" (seen in the pre-push run of 2026-12-22).
pub fn free_port() -> u16 {
    unique_port(|| {
        std::net::UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    })
}

/// The same for a TCP server (rclone): Windows can reserve a TCP port
/// while the same UDP port is free, so ask TCP.
pub fn free_tcp_port() -> u16 {
    unique_port(|| {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    })
}

fn unique_port(pick: impl Fn() -> u16) -> u16 {
    static GIVEN: std::sync::Mutex<std::collections::BTreeSet<u16>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    let mut given = GIVEN.lock().unwrap();
    loop {
        let port = pick();
        if given.insert(port) {
            return port;
        }
    }
}

pub fn cmd(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(BIN);
    c.arg("--home").arg(home).args(args);
    c
}

pub fn ok(home: &Path, args: &[&str]) -> String {
    let out = cmd(home, args).output().unwrap();
    assert!(
        out.status.success(),
        "syncmax {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// User files under `root`, by relative path with `/`.
///
/// Tests poll this while a daemon runs, so a subfolder or file can vanish
/// mid-walk (the daemon applies a delete, then prunes the emptied folder:
/// NotFound, 2026-12-22). What vanished is left out; the poll looks again.
/// `root` itself must exist.
pub fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn gone<T>(r: std::io::Result<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => panic!("reading the folder: {e}"),
        }
    }
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let entries = if dir == root {
            std::fs::read_dir(dir).unwrap()
        } else {
            let Some(rd) = gone(std::fs::read_dir(dir)) else {
                return;
            };
            rd
        };
        for e in entries {
            let Some(e) = gone(e) else { continue };
            let p = e.path();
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
                if let Some(bytes) = gone(std::fs::read(&p)) {
                    out.insert(key, bytes);
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

pub fn wait_until(what: &str, cond: impl FnMut() -> bool) {
    wait_for(what, LIMIT, cond);
}

pub fn wait_for(what: &str, limit: Duration, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < limit, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn noise(seed: u64, len: usize) -> Vec<u8> {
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

pub struct Daemon(Child);

impl Daemon {
    pub fn start(home: &Path) -> Self {
        Self::start_with_env(home, &[])
    }

    /// Start with extra environment variables (cloud store secrets).
    pub fn start_with_env(home: &Path, env: &[(&str, &str)]) -> Self {
        let child = cmd(home, &["run", "--stop-on-stdin-close"])
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        Self(child)
    }

    /// Close stdin and wait for a clean exit.
    pub fn stop(mut self) {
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

pub fn files_in(dir: &Path) -> Vec<PathBuf> {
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

/// A fresh temporary directory for one test.
pub fn temp(tag: &str) -> PathBuf {
    let tmp = std::env::temp_dir().join(format!("syncmax-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    tmp
}

/// Two homes under `tmp`, "desk" sharing folder `docs` at `<tmp>/a`, and
/// "laptop" receiving it at `<tmp>/b`. Returns (home_a, home_b, a, b).
pub fn paired(tmp: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let (home_a, home_b) = (tmp.join("home-a"), tmp.join("home-b"));
    let (dir_a, dir_b) = (tmp.join("a"), tmp.join("b"));
    std::fs::create_dir_all(&dir_a).unwrap();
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
    (home_a, home_b, dir_a, dir_b)
}
