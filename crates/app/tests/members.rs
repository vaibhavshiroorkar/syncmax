//! D61: everyone in a folder learns who else is in it, from the devices
//! they already sync with, and then syncs directly. The device that showed
//! the codes can be off.

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, Offer, StdOpener};

const LIMIT: Duration = Duration::from_secs(30);
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn free_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct Device {
    app: Arc<App>,
    dir: PathBuf,
}

impl Device {
    /// A PC listens; a phone does not.
    fn new(tmp: &tempfile::TempDir, name: &str, listens: bool) -> Self {
        let home = tmp.path().join(format!("home-{name}"));
        let app = Arc::new(App::open(home, Arc::new(StdOpener)).unwrap());
        // On every address, as the app does: pairing tells the others this
        // machine's LAN address, not loopback.
        let listen = listens.then(|| format!("0.0.0.0:{}", free_port()).parse().unwrap());
        app.set_up(name, listen).unwrap();
        let dir = tmp.path().join(name);
        Self { app, dir }
    }

    fn write(&self, file: &str) {
        std::fs::write(self.dir.join(file), file).unwrap();
    }

    fn has(&self, file: &str) -> bool {
        self.dir.join(file).exists()
    }

    /// The names of the devices it shares the folder with.
    fn knows(&self) -> Vec<String> {
        let peers = &self.app.folders().unwrap()[0].peers;
        let mut names: Vec<_> = peers.iter().map(|p| p.name.clone()).collect();
        names.sort();
        names
    }
}

/// `joiner` uses a code that `host` shows, and both keep running.
fn join(host: &Device, joiner: &Device) {
    let code = host
        .app
        .pair_show(Offer::Give(None), Some(LOOPBACK))
        .unwrap();
    let waiter = {
        let app = host.app.clone();
        std::thread::spawn(move || app.pair_wait(LIMIT))
    };
    joiner
        .app
        .pair_join(&code, Offer::Take(joiner.dir.clone()))
        .unwrap();
    waiter.join().unwrap().unwrap();
    joiner.app.start().unwrap();
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < LIMIT, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn host(tmp: &tempfile::TempDir) -> Device {
    let a = Device::new(tmp, "a", true);
    std::fs::create_dir_all(&a.dir).unwrap();
    a.write("start.txt");
    a.app.add_folder(a.dir.to_str().unwrap(), None).unwrap();
    a
}

#[test]
fn two_who_joined_sync_while_the_first_device_is_off() {
    let tmp = tempfile::tempdir().unwrap();
    let a = host(&tmp);
    let (b, c) = (Device::new(&tmp, "b", true), Device::new(&tmp, "c", true));
    join(&a, &b);
    join(&a, &c);
    wait("b and c know each other", || {
        b.knows() == ["a", "c"] && c.knows() == ["a", "b"]
    });
    wait("the first files", || {
        b.has("start.txt") && c.has("start.txt")
    });
    a.app.stop().unwrap();
    b.write("from-b.txt");
    wait("c gets b's file without a", || c.has("from-b.txt"));
    c.write("from-c.txt");
    wait("b gets c's file without a", || b.has("from-c.txt"));
    assert!(!a.has("from-b.txt"));

    // The log says who came, and nobody paired with them here.
    let id = b.app.folders().unwrap()[0].id.clone();
    let q = syncmax_app::ActivityQuery {
        limit: 20,
        ..Default::default()
    };
    let log = b.app.activity(&id, q).unwrap();
    let said =
        |action: &str, device: &str| log.iter().any(|l| l.action == action && l.device == device);
    assert!(said("paired", "a") && said("joined", "c"), "{log:?}");
    assert!(!said("paired", "c"));
    let c_log = log.iter().find(|l| l.path == "from-c.txt").unwrap();
    assert_eq!(c_log.device, "c", "its name is known without a restart");
}

#[test]
fn news_of_a_device_passes_on_through_others() {
    let tmp = tempfile::tempdir().unwrap();
    let a = host(&tmp);
    let (b, c) = (Device::new(&tmp, "b", true), Device::new(&tmp, "c", true));
    join(&a, &b);
    a.app.stop().unwrap();
    // c joins through b, so a hears of it later, and not from c.
    join(&b, &c);
    wait("c knows a", || c.knows() == ["a", "b"]);
    a.app.start().unwrap();
    wait("a knows c", || a.knows() == ["b", "c"]);
    b.app.stop().unwrap();
    c.write("from-c.txt");
    wait("a gets c's file without b", || a.has("from-c.txt"));
}

#[test]
fn phones_learn_the_pcs_but_not_each_other() {
    let tmp = tempfile::tempdir().unwrap();
    let a = host(&tmp);
    let p = Device::new(&tmp, "p", false);
    let q = Device::new(&tmp, "q", false);
    let b = Device::new(&tmp, "b", true);
    join(&a, &p);
    join(&a, &q);
    join(&a, &b);
    wait("everyone knows whom it can reach", || {
        b.knows() == ["a", "p", "q"] && p.knows() == ["a", "b"] && q.knows() == ["a", "b"]
    });
    a.app.stop().unwrap();
    p.write("from-p.txt");
    wait("q gets p's file through b", || q.has("from-p.txt"));

    // A phone's background run ends although one PC is off.
    let wait_for_pc = Duration::from_secs(3);
    let r = p.app.sync_once(LIMIT, wait_for_pc).unwrap();
    assert!(r.synced && r.seconds < 15.0, "{r:?}");
}
