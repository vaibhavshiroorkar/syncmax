//! This device as a whole (docs/plans/app-settings.md G1, G3, G15): its
//! name, the app's settings, leaving every folder and erasing the home.
//! Files in synced folders must survive all of it.

use std::path::Path;
use std::sync::Arc;

use syncmax_app::{App, AppSettings, MAX_DEVICE_NAME, StdOpener, Theme};

fn set_up(home: &Path) -> App {
    let app = App::open(home, Arc::new(StdOpener)).unwrap();
    app.set_up("pc", Some("127.0.0.1:0".parse().unwrap()))
        .unwrap();
    app
}

fn folder(root: &Path, name: &str) -> std::path::PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("keep.txt"), name).unwrap();
    dir
}

#[test]
fn renaming_the_device_keeps_it_running_and_refuses_bad_names() {
    let tmp = tempfile::tempdir().unwrap();
    let app = set_up(&tmp.path().join("home"));
    app.start().unwrap();
    let id = app.device().unwrap().id;

    app.rename_device("  Desk PC ").unwrap();
    let d = app.device().unwrap();
    assert_eq!((d.name.as_str(), d.id), ("Desk PC", id));
    assert!(app.is_running(), "a rename restarts the daemon it stopped");

    for bad in ["", "   ", "two\nlines", &"x".repeat(MAX_DEVICE_NAME + 1)] {
        let e = app.rename_device(bad).unwrap_err().to_string();
        assert!(e.contains("device name"), "{bad:?}: {e}");
    }
    assert_eq!(app.device().unwrap().name, "Desk PC");
    app.rename_device(&"y".repeat(MAX_DEVICE_NAME)).unwrap();
}

#[test]
fn app_settings_default_save_and_survive_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    {
        // Readable before setup: the setup screen follows the theme too.
        let app = App::open(&home, Arc::new(StdOpener)).unwrap();
        assert_eq!(app.app_settings().unwrap(), AppSettings::default());
        assert_eq!(app.app_settings().unwrap().theme, Theme::System);
        app.set_app_settings(&AppSettings {
            theme: Theme::Dark,
            close_to_tray: false,
            check_updates: false,
            update_checked_ms: 1_798_000_000_000,
            update_found: Some("0.3.0".into()),
            update_skipped: Some("0.2.9".into()),
            notify_conflicts: false,
            notify_asked: true,
            ..AppSettings::default()
        })
        .unwrap();
    }
    let app = App::open(&home, Arc::new(StdOpener)).unwrap();
    let s = app.app_settings().unwrap();
    assert_eq!((s.theme, s.close_to_tray), (Theme::Dark, false));
    assert_eq!(
        (s.check_updates, s.update_checked_ms),
        (false, 1_798_000_000_000)
    );
    assert_eq!(s.update_found.as_deref(), Some("0.3.0"));
    assert_eq!(s.update_skipped.as_deref(), Some("0.2.9"));

    assert!(!s.notify_conflicts && s.notify_stopped && s.notify_asked);

    // A file from before the update check (D36) turns it on.
    std::fs::write(
        home.join("app.json"),
        r#"{"theme": "dark", "close_to_tray": false}"#,
    )
    .unwrap();
    let old = app.app_settings().unwrap();
    assert_eq!((old.theme, old.check_updates), (Theme::Dark, true));
    assert_eq!((old.update_checked_ms, old.update_found), (0, None));
    assert!(old.notify_conflicts && !old.notify_asked);
    // Closing to the tray is the default, as before D32.
    assert!(AppSettings::default().close_to_tray);

    // A field this version does not know is ignored, a missing one takes
    // its default; a broken file is an error, not silently reset.
    std::fs::write(home.join("app.json"), r#"{"later": 1}"#).unwrap();
    assert_eq!(app.app_settings().unwrap(), AppSettings::default());
    std::fs::write(home.join("app.json"), "{not json").unwrap();
    assert!(app.app_settings().is_err());
}

#[test]
fn leaving_all_folders_keeps_every_file() {
    let tmp = tempfile::tempdir().unwrap();
    let app = set_up(&tmp.path().join("home"));
    let a = folder(tmp.path(), "a");
    let b = folder(tmp.path(), "b");
    app.add_folder(a.to_str().unwrap(), None).unwrap();
    app.add_folder(b.to_str().unwrap(), None).unwrap();
    app.start().unwrap();

    assert_eq!(app.leave_all_folders().unwrap(), 2);
    assert!(app.folders().unwrap().is_empty());
    assert!(app.is_running());
    assert_eq!(std::fs::read(a.join("keep.txt")).unwrap(), b"a");
    assert_eq!(std::fs::read(b.join("keep.txt")).unwrap(), b"b");
    assert_eq!(app.leave_all_folders().unwrap(), 0);
}

#[test]
fn erasing_the_device_leaves_files_and_unknown_home_files_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let app = set_up(&home);
    let a = folder(tmp.path(), "a");
    app.add_folder(a.to_str().unwrap(), None).unwrap();
    app.set_app_settings(&AppSettings {
        theme: Theme::Light,
        ..AppSettings::default()
    })
    .unwrap();
    std::fs::write(home.join("not-ours.txt"), b"mine").unwrap();
    app.start().unwrap();
    let old_id = app.device().unwrap().id;

    app.erase_device().unwrap();
    assert!(!app.is_set_up());
    assert!(!app.is_running());
    assert_eq!(app.app_settings().unwrap(), AppSettings::default());
    assert_eq!(std::fs::read(a.join("keep.txt")).unwrap(), b"a");
    assert_eq!(std::fs::read(home.join("not-ours.txt")).unwrap(), b"mine");
    let mut left: Vec<String> = std::fs::read_dir(&home)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["daemon.lock", "not-ours.txt"]);

    // A new device: new key, no folders. Adding the same place again
    // scans the files as new, so nothing is deleted.
    let d = app
        .set_up("pc again", Some("127.0.0.1:0".parse().unwrap()))
        .unwrap();
    assert_ne!(d.id, old_id);
    assert!(app.folders().unwrap().is_empty());
    app.add_folder(a.to_str().unwrap(), None).unwrap();
    app.start().unwrap();
    assert_eq!(std::fs::read(a.join("keep.txt")).unwrap(), b"a");
}
