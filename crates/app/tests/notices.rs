//! Notifications and the diagnostic report (G5, G10) with the real daemon:
//! two apps in one process sync a folder, then the folder goes away.

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, AppSettings, NoticeKind, Offer, StdOpener};

const LIMIT: Duration = Duration::from_secs(30);
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn open(home: &Path) -> App {
    App::open(home, Arc::new(StdOpener)).unwrap()
}

fn free_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Wait for the next news; more than one at once fails.
fn next(app: &App) -> NoticeKind {
    let start = Instant::now();
    loop {
        let n = app.new_notices().unwrap();
        if let Some(first) = n.first() {
            assert_eq!(n.len(), 1, "{n:?}");
            return first.kind;
        }
        assert!(start.elapsed() < LIMIT, "no news came");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Look for news for `d`; there must be none.
fn quiet(app: &App, d: Duration) {
    let start = Instant::now();
    while start.elapsed() < d {
        assert_eq!(app.new_notices().unwrap(), []);
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn first_sync_and_a_missing_folder_are_told_once_and_reports_name_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let secret = "zebra-taxes";
    let dir_pc = tmp.path().join(secret);
    let dir_phone = tmp.path().join("phone-copy");
    std::fs::create_dir_all(&dir_pc).unwrap();
    std::fs::write(dir_pc.join("zebra-file.txt"), b"pc").unwrap();

    let home = tmp.path().join("home-phone");
    assert!(syncmax_app::log_to_file(&home, |_| {}));
    let pc = Arc::new(open(&tmp.path().join("home-pc")));
    let phone = open(&home);
    let listen = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    pc.set_up("zebra-desk", Some(listen)).unwrap();
    phone.set_up("zebra-phone", None).unwrap();
    // Before any folder, as the app does: later folders are all news.
    assert_eq!(phone.new_notices().unwrap(), []);
    pc.add_folder(dir_pc.to_str().unwrap(), Some(secret))
        .unwrap();
    let code = pc.pair_show(Offer::Give(None), Some(LOOPBACK)).unwrap();
    let waiter = {
        let pc = pc.clone();
        std::thread::spawn(move || pc.pair_wait(LIMIT))
    };
    phone
        .pair_join(&code, Offer::Take(dir_phone.clone()))
        .unwrap();
    waiter.join().unwrap().unwrap();
    pc.start().unwrap();
    phone.start().unwrap();
    assert_eq!(next(&phone), NoticeKind::FirstSync);
    assert_eq!(
        std::fs::read(dir_phone.join("zebra-file.txt")).unwrap(),
        b"pc"
    );
    phone.stop().unwrap();

    // The folder goes away. Each run is one background job; only the first
    // tells, also after the app was closed in between.
    let away = tmp.path().join("moved");
    std::fs::rename(&dir_phone, &away).unwrap();
    phone.start().unwrap();
    assert_eq!(next(&phone), NoticeKind::Stopped);
    phone.stop().unwrap();
    drop(phone);
    let phone = open(&home);
    phone.start().unwrap();
    quiet(&phone, Duration::from_secs(4));
    phone.stop().unwrap();

    // With the kind off nothing is shown, and it still counts as told.
    std::fs::rename(&away, &dir_phone).unwrap();
    phone.start().unwrap();
    quiet(&phone, Duration::from_secs(4));
    assert_eq!(phone.folders().unwrap()[0].stopped, None);
    phone.stop().unwrap();
    phone
        .set_app_settings(&AppSettings {
            notify_stopped: false,
            ..AppSettings::default()
        })
        .unwrap();
    std::fs::rename(&dir_phone, &away).unwrap();
    phone.start().unwrap();
    quiet(&phone, Duration::from_secs(4));
    phone.set_app_settings(&AppSettings::default()).unwrap();
    quiet(&phone, Duration::from_secs(1));

    // Rule 6: the folder that went missing deleted nothing elsewhere.
    assert_eq!(std::fs::read(dir_pc.join("zebra-file.txt")).unwrap(), b"pc");

    // The log on this device has names in it, so the report is tested
    // against real ones.
    let raw = std::fs::read_to_string(home.join("logs").join("syncmax.log")).unwrap();
    assert!(raw.contains("zebra"), "{raw}");
    let report = phone.diagnostics("0.2.7", "Test OS 1").unwrap();
    assert!(report.contains("Folder 1: path, two-way"), "{report}");
    assert!(report.contains("stopped yes"), "{report}");
    assert!(report.contains(" listening\n"), "{report}");
    let config = std::fs::read_to_string(home.join("config.json")).unwrap();
    let config: serde_json::Value = serde_json::from_str(&config).unwrap();
    let mut private = vec![
        "zebra".to_string(),
        "phone-copy".into(),
        "127.0.0.1".into(),
        tmp.path().file_name().unwrap().to_str().unwrap().into(),
        phone.device().unwrap().id[..8].into(),
        pc.device().unwrap().id[..8].into(),
    ];
    private.push(config["folders"][0]["key"].as_str().unwrap()[..8].into());
    private.push(config["folders"][0]["id"].as_str().unwrap()[..8].into());
    for p in private {
        assert!(!report.contains(&p), "{p} is in the report:\n{report}");
    }
}
