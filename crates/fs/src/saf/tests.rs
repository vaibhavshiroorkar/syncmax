use std::io::{self, Read};

use super::fake::FakeSaf;
use super::{STAGE_DIR, SafFs};
use crate::Fs;

fn setup() -> (FakeSaf, SafFs<FakeSaf>) {
    let fake = FakeSaf::default();
    (fake.clone(), SafFs::new(fake))
}

fn read(fs: &SafFs<FakeSaf>, path: &str) -> Vec<u8> {
    let mut out = Vec::new();
    fs.open_read(path).unwrap().read_to_end(&mut out).unwrap();
    out
}

/// Files (not folders) anywhere under `dir`.
fn files_under(fake: &FakeSaf, dir: &str) -> Vec<String> {
    let t = fake.tree.lock().unwrap();
    let prefix = format!("{dir}/");
    t.nodes
        .iter()
        .filter(|(p, n)| !n.0 && p.starts_with(&prefix))
        .map(|(p, _)| p.clone())
        .collect()
}

#[test]
fn passes_the_conformance_suite() {
    let (_, fs) = setup();
    let passed = crate::conformance::run(&fs).unwrap();
    assert_eq!(passed.len(), crate::conformance::CHECKS.len());
}

/// The gap in the first SafBridge draft: a user file on its way to history
/// sat in the stage folder when the last move failed, and stayed there.
#[test]
fn a_failed_last_move_puts_a_user_file_back() {
    let (fake, fs) = setup();
    fake.tree.lock().unwrap().put("a/c.txt", b"mine");
    let hist_dir = ".syncmax/history/a";
    fake.before_move(move |t, path, to_dir| {
        // Another writer takes the history name just before the last move.
        if to_dir == hist_dir && path.starts_with(STAGE_DIR) {
            t.put(".syncmax/history/a/c~1.txt", b"other");
        }
    });
    let err = fs
        .rename_noreplace("a/c.txt", ".syncmax/history/a/c~1.txt")
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{err}");
    assert_eq!(read(&fs, "a/c.txt"), b"mine", "the file is back");
    assert_eq!(read(&fs, ".syncmax/history/a/c~1.txt"), b"other");
    assert!(
        files_under(&fake, STAGE_DIR).is_empty(),
        "nothing left in stage"
    );
}

/// The engine removes the temp file after `AlreadyExists`, so the temp file
/// must be back at its own path.
#[test]
fn a_failed_last_move_puts_a_temp_file_back() {
    let (fake, fs) = setup();
    let (tmp, mut f) = fs.create_temp().unwrap();
    f.write_at(0, b"new").unwrap();
    drop(f);
    fake.before_move(|t, _, to_dir| {
        if to_dir == "docs" {
            t.put("docs/r.txt", b"user");
        }
    });
    fake.tree
        .lock()
        .unwrap()
        .nodes
        .insert("docs".into(), (true, vec![], 0));
    let err = fs.rename_noreplace(&tmp, "docs/r.txt").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(read(&fs, "docs/r.txt"), b"user");
    assert_eq!(read(&fs, &tmp), b"new");
    fs.remove_owned(&tmp).unwrap();
}

/// A provider that changes a name (FAT characters) must not leave the file
/// under a name nobody asked for.
#[test]
fn a_changed_name_is_undone() {
    let (fake, fs) = setup();
    fake.tree.lock().unwrap().put("a.txt", b"1");
    let err = fs.rename_noreplace("a.txt", "a?.txt").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(read(&fs, "a.txt"), b"1");
    assert!(fs.stat("a_.txt").unwrap().is_none());
}

/// A folder delete takes its contents, so a file that lands in an empty
/// folder while it is pruned must survive.
#[test]
fn pruning_keeps_a_file_that_arrives_meanwhile() {
    let (fake, fs) = setup();
    fake.tree
        .lock()
        .unwrap()
        .nodes
        .insert("d".into(), (true, vec![], 0));
    fake.before_move(|t, path, _| {
        if path == "d" {
            t.put("d/late.txt", b"late");
        }
    });
    assert!(!fs.remove_empty_dir("d").unwrap());
    assert_eq!(read(&fs, "d/late.txt"), b"late");
    assert!(files_under(&fake, STAGE_DIR).is_empty());
}

#[test]
fn removing_a_folder_is_refused() {
    let (_, fs) = setup();
    let (tmp, f) = fs.create_temp().unwrap();
    drop(f);
    let dir = tmp.rsplit_once('/').unwrap().0;
    assert!(fs.remove_owned(dir).is_err());
    assert!(fs.stat(&tmp).unwrap().is_some());
}
