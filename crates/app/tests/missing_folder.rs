//! An idle folder that goes away, and comes back, shows it well before the
//! next full scan (every 30 s), though no poll reads its marker.

use std::sync::Arc;
use std::time::{Duration, Instant};
use syncmax_app::{App, StdOpener};

const SOON: Duration = Duration::from_secs(15);

fn wait_stopped(app: &App, want: bool) {
    let start = Instant::now();
    while app.folders().unwrap()[0].stopped.is_some() != want {
        assert!(start.elapsed() < SOON, "stopped is not {want} yet");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn an_idle_folder_that_goes_away_shows_it_and_recovers() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("photos");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), b"a").unwrap();
    let app = App::open(tmp.path().join("home"), Arc::new(StdOpener)).unwrap();
    app.set_up("pc", Some("127.0.0.1:0".parse().unwrap()))
        .unwrap();
    app.add_folder(dir.to_str().unwrap(), None).unwrap();
    app.start().unwrap();
    // Past the first scan, so that one cannot be what notices.
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(app.folders().unwrap()[0].stopped, None);

    let marker = dir.join(".syncmax").join("folder-id");
    let id = std::fs::read(&marker).unwrap();
    std::fs::remove_file(&marker).unwrap();
    wait_stopped(&app, true);
    std::fs::write(&marker, id).unwrap();
    wait_stopped(&app, false);
    app.stop().unwrap();
}
