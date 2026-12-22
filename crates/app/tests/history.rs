//! History and conflict calls on a real folder: first on the running
//! daemon's folder thread, then with the daemon stopped, when the app
//! opens the engine itself (plans/history-and-conflicts.md).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncmax_app::{App, HistorySettings, Keep, StdOpener};

const LIMIT: Duration = Duration::from_secs(30);
const COPY: &str = "notes (conflict, laptop, 2026-12-14 1032).txt";

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < LIMIT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn read(p: &Path) -> Option<Vec<u8>> {
    std::fs::read(p).ok()
}

#[test]
fn history_and_conflicts_with_the_daemon_running_and_stopped() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("docs");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("notes.txt"), b"kept at the path").unwrap();
    // A conflict copy as another device would have sent it.
    std::fs::write(dir.join(COPY), b"the other side").unwrap();

    let app = App::open(tmp.path().join("home"), Arc::new(StdOpener)).unwrap();
    app.set_up("pc", Some("127.0.0.1:0".parse().unwrap()))
        .unwrap();
    let folder = app.add_folder(dir.to_str().unwrap(), None).unwrap().id;

    // Daemon running: calls go to the folder thread.
    app.start().unwrap();
    wait_until("the first scan finds the conflict", || {
        app.conflicts(&folder).unwrap().len() == 1
    });
    let c = &app.conflicts(&folder).unwrap()[0];
    assert_eq!((c.path.as_str(), c.copy_path.as_str()), ("notes.txt", COPY));
    assert_eq!(c.copy.device, "laptop");
    assert_eq!(c.current.as_ref().unwrap().device, "pc");
    wait_until("the status counts it", || {
        app.folders().unwrap()[0].conflicts == 1
    });

    app.resolve(&folder, COPY, Keep::Copy).unwrap();
    assert_eq!(read(&dir.join("notes.txt")).unwrap(), b"the other side");
    assert!(read(&dir.join(COPY)).is_none());
    assert!(app.conflicts(&folder).unwrap().is_empty());
    wait_until("the status counts none", || {
        app.folders().unwrap()[0].conflicts == 0
    });
    // Resolving it again is refused with a sentence, and changes nothing.
    let again = app.resolve(&folder, COPY, Keep::Copy).unwrap_err();
    assert!(again.to_string().contains("gone"), "{again}");

    // Daemon stopped: the app opens the engine itself.
    assert!(app.stop().unwrap());
    let h = app.history(&folder).unwrap();
    assert_eq!(h.len(), 1, "{h:?}");
    assert_eq!(h[0].path, "notes.txt");
    assert_eq!(h[0].reason, "conflict resolved");
    assert_eq!(h[0].size, b"kept at the path".len() as u64);
    assert_eq!(app.restore(&folder, h[0].id).unwrap(), "notes.txt");
    assert_eq!(read(&dir.join("notes.txt")).unwrap(), b"kept at the path");

    // The restore kept what it replaced, and nothing else is listed.
    let h = app.history(&folder).unwrap();
    assert_eq!(h.len(), 1, "{h:?}");
    assert_eq!(h[0].reason, "replaced");
    assert_eq!(h[0].size, b"the other side".len() as u64);
    let unknown = app.restore(&folder, h[0].id + 1000).unwrap_err();
    assert!(unknown.to_string().contains("no kept version"), "{unknown}");
}

/// History settings and "Empty history" (D31), with the daemon running and
/// stopped: the settings stay, the status shows what is kept, and emptying
/// removes kept versions only.
#[test]
fn history_settings_and_empty_history_running_and_stopped() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("docs");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("notes.txt"), b"kept at the path").unwrap();
    std::fs::write(dir.join(COPY), b"the other side").unwrap();
    let app = App::open(tmp.path().join("home"), Arc::new(StdOpener)).unwrap();
    app.set_up("pc", Some("127.0.0.1:0".parse().unwrap()))
        .unwrap();
    let folder = app.add_folder(dir.to_str().unwrap(), None).unwrap().id;
    app.start().unwrap();
    wait_until("the first scan finds the conflict", || {
        app.conflicts(&folder).unwrap().len() == 1
    });
    app.resolve(&folder, COPY, Keep::Copy).unwrap();

    let f = app.folders().unwrap().remove(0);
    assert_eq!(f.history, HistorySettings::default());
    assert_eq!(f.history_versions, 1);
    assert_eq!(f.history_bytes, b"kept at the path".len() as u64);

    let week = HistorySettings {
        keep_days: Some(7),
        max_bytes: Some(1 << 30),
    };
    assert_eq!(app.set_history_settings(&folder, week).unwrap(), 0);
    assert_eq!(app.folders().unwrap()[0].history, week);
    let zero = HistorySettings {
        keep_days: Some(0),
        max_bytes: None,
    };
    let refused = app.set_history_settings(&folder, zero).unwrap_err();
    assert!(
        refused.to_string().contains("at least one day"),
        "{refused}"
    );

    assert!(app.stop().unwrap());
    assert_eq!(app.folders().unwrap()[0].history, week);
    assert_eq!(app.empty_history(&folder).unwrap(), 1);
    assert!(app.history(&folder).unwrap().is_empty());
    let f = app.folders().unwrap().remove(0);
    assert_eq!((f.history_versions, f.history_bytes), (0, 0));
    assert_eq!(read(&dir.join("notes.txt")).unwrap(), b"the other side");

    app.start().unwrap();
    assert_eq!(app.empty_history(&folder).unwrap(), 0);
    assert_eq!(app.folders().unwrap()[0].history, week);
}
