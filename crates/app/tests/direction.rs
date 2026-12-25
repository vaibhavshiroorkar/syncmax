//! Folder settings reach both the running daemon and a stopped folder.

use std::sync::Arc;
use syncmax_app::{App, Direction::*, FileQuery, StdOpener};

#[test]
fn direction_is_local_and_survives_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("photos");
    std::fs::create_dir_all(&dir).unwrap();
    let app = App::open(tmp.path().join("home"), Arc::new(StdOpener)).unwrap();
    app.set_up("pc", Some("127.0.0.1:0".parse().unwrap()))
        .unwrap();
    let folder = app.add_folder(dir.to_str().unwrap(), None).unwrap().id;
    assert_eq!(app.folders().unwrap()[0].direction, TwoWay);
    let backup = ReceiveOnly { keep_deleted: true };
    app.set_direction(&folder, backup).unwrap();
    std::fs::write(dir.join("local"), b"private").unwrap();
    app.start().unwrap();
    assert!(app.push_mine(&folder).is_err());
    assert_eq!(app.folders().unwrap()[0].direction, backup);
    app.undo_local(&folder).unwrap();
    assert!(!dir.join("local").exists());
    let h = app.history(&folder).unwrap();
    assert_eq!(h[0].reason, "undone");
    assert_eq!(app.restore(&folder, h[0].id).unwrap(), "local");
    assert_eq!(app.folders().unwrap()[0].not_sent, 1);
    assert!(
        app.list_files(&folder, "", &FileQuery::default(), None, 10)
            .unwrap()
            .items[0]
            .not_sent
    );
    app.set_direction(&folder, SendOnly).unwrap();
    app.stop().unwrap();
    let f = &app.folders().unwrap()[0];
    assert_eq!(f.direction, SendOnly);
    assert_eq!(f.not_sent, 0);
    assert!(app.undo_local(&folder).is_err());
    app.push_mine(&folder).unwrap();
    assert_eq!(std::fs::read(dir.join("local")).unwrap(), b"private");
}
