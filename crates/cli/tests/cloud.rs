//! M3 steps 8 and 9: two homes that never run at the same time sync
//! through a cloud store, through the real binary: a folder on local disk
//! (OpenDAL `fs`), and rclone's WebDAV and S3 servers on loopback as
//! stand-ins for real providers. The rclone tests skip, with a message,
//! when rclone is not installed. Real providers run the same scenario from
//! an ignored test (`scripts/cloud_real.sh`).

mod common;

use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use common::{Daemon, files, files_in, free_port, noise, ok, paired, temp, wait_for};
use serde_json::Value;
use syncmax_store::Store;
use syncmax_store::dal::OpenDalStore;

/// Uploads through a loopback server in a debug build can take a while.
const SLOW: Duration = Duration::from_secs(120);

/// A store as `cloud add` takes it, plus the environment its `$VAR`
/// options read, and where to read back what it holds.
struct StoreConf<'a> {
    scheme: String,
    opts: Vec<String>,
    env: Vec<(&'static str, String)>,
    objects: Objects<'a>,
}

enum Objects<'a> {
    /// A stand-in's directory on this disk: the raw files.
    Dir(PathBuf),
    /// A real provider, read through OpenDAL.
    Store(&'a dyn Store),
}

impl Objects<'_> {
    /// Every stored object: (path, bytes).
    fn read(&self) -> Vec<(String, Vec<u8>)> {
        match self {
            Self::Dir(d) => files_in(d)
                .into_iter()
                .map(|p| (p.to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
                .collect(),
            Self::Store(s) => s
                .list("")
                .expect("list the store")
                .into_iter()
                .map(|m| (m.path.clone(), s.get(&m.path).expect("read an object")))
                .collect(),
        }
    }
}

fn json_in(dir: &Path) -> Option<Value> {
    let file = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|x| x == "json"))?;
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// The engine's sequence number, once every change up to it is committed
/// to the store and the folder is idle; None while anything is pending.
fn committed(home: &Path) -> Option<u64> {
    let folder = json_in(&home.join("status"))?;
    let cloud = json_in(&home.join("status").join("cloud"))?;
    let seq = folder["local_seq"].as_u64()?;
    let done = folder["idle"] == true
        && cloud["connected"] == true
        && cloud["uploading"] == false
        && cloud["committed_upto"].as_u64()? >= seq;
    done.then_some(seq)
}

/// Wait until the daemon of `home` has committed a sequence past `after`.
fn wait_committed(what: &str, home: &Path, after: u64) -> u64 {
    let mut seq = 0;
    wait_for(what, SLOW, || {
        seq = committed(home).unwrap_or(0);
        seq > after
    });
    seq
}

/// The scenario every store runs: a writes, stops; b starts, gets a's
/// files from the store alone, edits and deletes, stops; a starts and gets
/// b's changes. Then no stored byte shows a file name or its content.
fn never_together(tag: &str, store: StoreConf) {
    let tmp = temp(tag);
    let (home_a, home_b, dir_a, dir_b) = paired(&tmp);
    for home in [&home_a, &home_b] {
        let mut args = vec!["cloud", "add", "cloud1", store.scheme.as_str()];
        for o in &store.opts {
            args.extend(["--opt", o.as_str()]);
        }
        ok(home, &args);
    }
    let env: Vec<(&str, &str)> = store.env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let secret_name = "secret-plan-name.txt";
    let secret = b"THE CONTENT THE STORE MUST NEVER SEE".repeat(50);
    std::fs::create_dir_all(dir_a.join("sub")).unwrap();
    std::fs::write(dir_a.join(secret_name), &secret).unwrap();
    std::fs::write(dir_a.join("sub/big.bin"), noise(3, 900_000)).unwrap();

    let a = Daemon::start_with_env(&home_a, &env);
    wait_committed("a uploads its files", &home_a, 0);
    a.stop();

    let b = Daemon::start_with_env(&home_b, &env);
    wait_for("b gets a's files from the store", SLOW, || {
        files(&dir_b) == files(&dir_a)
    });
    let seen = wait_committed("b settles", &home_b, 0);
    std::fs::write(dir_b.join(secret_name), b"edited on b").unwrap();
    std::fs::remove_file(dir_b.join("sub/big.bin")).unwrap();
    wait_committed("b uploads its edits", &home_b, seen);
    b.stop();

    let a = Daemon::start_with_env(&home_a, &env);
    wait_for("a gets b's edits from the store", SLOW, || {
        files(&dir_a) == files(&dir_b)
    });
    a.stop();
    assert!(!dir_a.join("sub/big.bin").exists(), "the delete reached a");

    let stored = store.objects.read();
    assert!(stored.len() > 2, "{} objects in the store", stored.len());
    for (name, bytes) in stored {
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("secret-plan") && !name.contains("secret-plan"));
        assert!(!text.contains("NEVER SEE"), "content in the clear");
    }
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn homes_never_running_together_sync_through_a_disk_store() {
    let objects = temp("cloud-fs-store");
    never_together(
        "cloud-fs",
        StoreConf {
            scheme: "fs".into(),
            opts: vec![format!("root={}", objects.display())],
            env: Vec::new(),
            objects: Objects::Dir(objects.clone()),
        },
    );
    std::fs::remove_dir_all(&objects).unwrap();
}

/// A paused folder does no cloud work (D25): the daemon runs, the store
/// gets nothing; after `folder resume` the waiting files go up.
#[test]
fn a_paused_folder_does_no_cloud_work() {
    let tmp = temp("cloud-paused");
    let objects = tmp.join("store");
    let (home, dir) = (tmp.join("home"), tmp.join("docs"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), b"waits for resume").unwrap();
    let listen = format!("127.0.0.1:{}", free_port());
    ok(&home, &["init", "--name", "desk", "--listen", &listen]);
    ok(&home, &["folder", "add", dir.to_str().unwrap()]);
    let root = format!("root={}", objects.display());
    ok(&home, &["cloud", "add", "cloud1", "fs", "--opt", &root]);
    assert!(ok(&home, &["folder", "pause"]).contains("paused"));

    let d = Daemon::start(&home);
    std::thread::sleep(Duration::from_secs(4));
    d.stop();
    assert!(
        files_in(&objects).is_empty(),
        "a paused folder wrote to the store"
    );
    let status = json_in(&home.join("status")).expect("a paused folder writes status");
    assert_eq!(status["paused"], true);

    assert!(ok(&home, &["folder", "resume"]).contains("live"));
    let d = Daemon::start(&home);
    wait_committed("the waiting file goes up", &home, 0);
    d.stop();
    assert!(!files_in(&objects).is_empty());
    std::fs::remove_dir_all(&tmp).unwrap();
}

/// The rclone binary: on PATH, or where winget links it on Windows.
fn rclone() -> Option<PathBuf> {
    let on_path = Command::new("rclone")
        .arg("version")
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if on_path {
        return Some(PathBuf::from("rclone"));
    }
    let local = std::env::var_os("LOCALAPPDATA")?;
    let p = Path::new(&local).join("Microsoft/WinGet/Links/rclone.exe");
    p.exists().then_some(p)
}

// Windows can reserve a TCP port while the same UDP port is free.
// Ask TCP for the port rclone will listen on.
fn server_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// An rclone server on loopback, stopped when dropped.
struct Server(Child);

impl Server {
    fn start(rclone: &Path, args: &[&str], port: u16) -> Self {
        let addr = format!("127.0.0.1:{port}");
        let child = Command::new(rclone)
            .args(args)
            .args(["--addr", &addr])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let server = Self(child);
        wait_for("rclone to listen", Duration::from_secs(20), || {
            TcpStream::connect(&addr).is_ok()
        });
        server
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn homes_never_running_together_sync_through_rclone_webdav() {
    let Some(rclone) = rclone() else {
        eprintln!("SKIPPED: rclone not found; install it to run this test");
        return;
    };
    let objects = temp("cloud-dav-store");
    let port = server_port();
    let _server = Server::start(
        &rclone,
        &[
            "serve",
            "webdav",
            objects.to_str().unwrap(),
            "--user",
            "test",
            "--pass",
            "local-only",
        ],
        port,
    );
    never_together(
        "cloud-dav",
        StoreConf {
            scheme: "webdav".into(),
            opts: vec![
                format!("endpoint=http://127.0.0.1:{port}"),
                "username=test".into(),
                // Read from the environment, as a real password would be.
                "password=$SYNCMAX_TEST_DAV_PASS".into(),
            ],
            env: vec![("SYNCMAX_TEST_DAV_PASS", "local-only".into())],
            objects: Objects::Dir(objects.clone()),
        },
    );
    drop(_server);
    std::fs::remove_dir_all(&objects).unwrap();
}

#[test]
fn homes_never_running_together_sync_through_rclone_s3() {
    let Some(rclone) = rclone() else {
        eprintln!("SKIPPED: rclone not found; install it to run this test");
        return;
    };
    let root = temp("cloud-s3-store");
    // rclone serves each top-level directory as a bucket.
    let objects = root.join("syncmax-test");
    std::fs::create_dir_all(&objects).unwrap();
    let port = server_port();
    let _server = Server::start(
        &rclone,
        &[
            "serve",
            "s3",
            root.to_str().unwrap(),
            "--auth-key",
            "test,local-only-secret",
        ],
        port,
    );
    never_together(
        "cloud-s3",
        StoreConf {
            scheme: "s3".into(),
            opts: vec![
                format!("endpoint=http://127.0.0.1:{port}"),
                "bucket=syncmax-test".into(),
                "region=us-east-1".into(),
                "access_key_id=test".into(),
                "secret_access_key=$SYNCMAX_TEST_S3_SECRET".into(),
                "disable_config_load=true".into(),
                "disable_ec2_metadata=true".into(),
            ],
            env: vec![("SYNCMAX_TEST_S3_SECRET", "local-only-secret".into())],
            objects: Objects::Dir(objects),
        },
    );
    drop(_server);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The options of real target NAME from `SYNCMAX_CLOUD_<NAME>_<OPTION>`
/// variables, as (option, variable name), and its scheme.
fn real_target(name: &str) -> (String, Vec<(String, String)>) {
    let prefix = format!("SYNCMAX_CLOUD_{}_", name.to_uppercase());
    let scheme = std::env::var(format!("{prefix}SCHEME"))
        .unwrap_or_else(|_| panic!("{prefix}SCHEME is not set"));
    let mut opts: Vec<(String, String)> = std::env::vars()
        .filter_map(|(k, _)| {
            let opt = k.strip_prefix(&prefix)?.to_lowercase();
            (opt != "scheme").then_some((opt, k))
        })
        .collect();
    opts.sort();
    (scheme, opts)
}

/// Real providers (M3 step 10). `scripts/cloud_real.sh` loads the
/// gitignored `.env` and runs this; `scripts/cloud-real.env.example`
/// lists the variables. Each target runs in a fresh folder under its
/// root, which is searched for names and content and deleted afterwards.
#[test]
#[ignore = "needs real provider logins: run scripts/cloud_real.sh"]
fn homes_never_running_together_sync_through_real_stores() {
    let targets = std::env::var("SYNCMAX_CLOUD_TARGETS")
        .expect("SYNCMAX_CLOUD_TARGETS names the targets, such as \"r2 dav gdrive onedrive\"");
    let run = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for name in targets.split_whitespace() {
        let (scheme, vars) = real_target(name);
        let base = vars
            .iter()
            .find(|(k, _)| k == "root")
            .map(|(_, var)| std::env::var(var).unwrap())
            .unwrap_or_else(|| "/".into());
        let root = format!("{}/syncmax-e2e-{run}/", base.trim_end_matches('/'));
        // Secrets go to the daemon as `$VAR`, the way a user's config would.
        let mut opts: Vec<String> = vars
            .iter()
            .filter(|(k, _)| k != "root")
            .map(|(k, var)| format!("{k}=${var}"))
            .collect();
        opts.push(format!("root={root}"));
        let resolved: Vec<(String, String)> = vars
            .iter()
            .filter(|(k, _)| k != "root")
            .map(|(k, var)| (k.clone(), std::env::var(var).unwrap()))
            .chain([("root".to_string(), root.clone())])
            .collect();
        let store = OpenDalStore::new(&scheme, resolved).expect("open the store");
        eprintln!("cloud target {name} ({scheme}): {root}");
        never_together(
            &format!("cloud-real-{name}"),
            StoreConf {
                scheme: scheme.clone(),
                opts,
                env: Vec::new(),
                objects: Objects::Store(&store),
            },
        );
        for m in store.list("").expect("list the run folder") {
            store.delete(&m.path).expect("delete a test object");
        }
    }
}
