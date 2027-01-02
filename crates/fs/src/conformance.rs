//! A conformance suite for [`Fs`] implementations: the file rules the
//! engine relies on (ARCHITECTURE, "Never lose a file", rules 1 and 2).
//!
//! It is ordinary code, not `#[cfg(test)]`, so it can also run where
//! `cargo test` cannot: the Android app runs it on its SAF file system on
//! a device. Run it on an empty folder; it leaves files behind.

use std::io::{self, Read};

use crate::{Fs, MARKER, Placed, Placement};

type Check = fn(&dyn Fs) -> Result<(), String>;

/// Every check, by name, in the order they run.
pub const CHECKS: &[(&str, Check)] = &[
    ("marker", marker),
    ("temp then move into new folders", temp_then_move),
    ("a move never replaces", never_replaces),
    ("walk sees user files only", walk_user_only),
    ("walk skips ignored directories", walk_except),
    ("move to history and back", history_round_trip),
    ("rename in the same folder", same_folder_rename),
    ("mtime round trips to the millisecond, where kept", mtime),
    ("only temp and history files can be removed", removals),
    ("clearing temp keeps history", clear_tmp),
    ("empty folders prune upwards", prune),
    ("missing files", missing),
    ("non-ASCII names", unicode),
    ("several temps placed in one call", place_many),
    ("empty folders are made, seen and removed", empty_dirs),
    ("a folder moves whole and never replaces", move_dir),
];

/// Run every check on `fs`, which must be an empty folder. Returns the
/// names of the checks that passed, or the first failure.
pub fn run(fs: &dyn Fs) -> Result<Vec<&'static str>, String> {
    let mut passed = Vec::new();
    for (name, check) in CHECKS {
        check(fs).map_err(|e| format!("{name}: {e}"))?;
        passed.push(*name);
    }
    Ok(passed)
}

fn io(what: &str) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("{what}: {e}")
}

fn ensure(ok: bool, what: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(what.to_string()) }
}

/// Make a user file the way the engine does: a temp file, then a move.
fn put(fs: &dyn Fs, path: &str, data: &[u8]) -> Result<(), String> {
    let (tmp, mut f) = fs.create_temp().map_err(io("create temp"))?;
    // Out of order, as fetched chunks arrive.
    let half = data.len() / 2;
    f.write_at(half as u64, &data[half..])
        .map_err(io("write"))?;
    f.write_at(0, &data[..half]).map_err(io("write"))?;
    f.sync().map_err(io("sync"))?;
    drop(f);
    fs.rename_noreplace(&tmp, path).map_err(io("move temp"))
}

fn read(fs: &dyn Fs, path: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    fs.open_read(path)
        .map_err(io(path))?
        .read_to_end(&mut out)
        .map_err(io(path))?;
    Ok(out)
}

fn walk(fs: &dyn Fs) -> Result<Vec<(String, u64)>, String> {
    let mut seen = Vec::new();
    fs.walk(&mut |m| seen.push((m.path, m.size)))
        .map_err(io("walk"))?;
    seen.sort();
    Ok(seen)
}

fn marker(fs: &dyn Fs) -> Result<(), String> {
    ensure(
        !fs.marker_matches("id-1").map_err(io("marker"))?,
        "marker before it was written",
    )?;
    fs.write_marker("id-1").map_err(io("write marker"))?;
    ensure(
        fs.marker_matches("id-1").map_err(io("marker"))?,
        "marker not found",
    )?;
    ensure(
        !fs.marker_matches("id-2").map_err(io("marker"))?,
        "wrong marker matched",
    )?;
    ensure(
        fs.stat(MARKER).map_err(io("stat"))?.is_some(),
        "marker has no stat",
    )
}

fn temp_then_move(fs: &dyn Fs) -> Result<(), String> {
    put(fs, "a/b/c.txt", b"hello world")?;
    ensure(read(fs, "a/b/c.txt")? == b"hello world", "content differs")?;
    let st = fs.stat("a/b/c.txt").map_err(io("stat"))?;
    ensure(st.map(|m| m.size) == Some(11), "wrong size")
}

fn never_replaces(fs: &dyn Fs) -> Result<(), String> {
    put(fs, "keep.txt", b"original")?;
    let (tmp, mut f) = fs.create_temp().map_err(io("create temp"))?;
    f.write_at(0, b"intruder").map_err(io("write"))?;
    f.sync().map_err(io("sync"))?;
    drop(f);
    match fs.rename_noreplace(&tmp, "keep.txt") {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        other => return Err(format!("expected AlreadyExists, got {other:?}")),
    }
    ensure(
        read(fs, "keep.txt")? == b"original",
        "the existing file changed",
    )?;
    ensure(read(fs, &tmp)? == b"intruder", "the temp file changed")?;
    fs.remove_owned(&tmp).map_err(io("remove temp"))
}

fn walk_user_only(fs: &dyn Fs) -> Result<(), String> {
    let seen = walk(fs)?;
    let want = vec![("a/b/c.txt".to_string(), 11), ("keep.txt".to_string(), 8)];
    ensure(seen == want, &format!("walk saw {seen:?}"))
}

/// The folder holds `a/b/c.txt` and `keep.txt` here (see
/// [`walk_user_only`]). Skipping `a` hides everything under it, and the
/// walk asks about `a` before anything inside it.
fn walk_except(fs: &dyn Fs) -> Result<(), String> {
    let mut asked = Vec::new();
    let mut seen = Vec::new();
    fs.walk_except(
        &mut |dir| {
            asked.push(dir.to_string());
            dir == "a"
        },
        &mut |m| seen.push(m.path),
    )
    .map_err(io("walk"))?;
    ensure(seen == ["keep.txt"], &format!("walk saw {seen:?}"))?;
    ensure(asked == ["a"], &format!("walk asked about {asked:?}"))
}

fn history_round_trip(fs: &dyn Fs) -> Result<(), String> {
    let hist = ".syncmax/history/a/b/c~20261215-101500.txt";
    fs.rename_noreplace("a/b/c.txt", hist)
        .map_err(io("to history"))?;
    ensure(
        fs.stat("a/b/c.txt").map_err(io("stat"))?.is_none(),
        "old path still there",
    )?;
    ensure(read(fs, hist)? == b"hello world", "history content differs")?;
    fs.rename_noreplace(hist, "a/b/c.txt")
        .map_err(io("restore"))?;
    ensure(
        read(fs, "a/b/c.txt")? == b"hello world",
        "restored content differs",
    )
}

fn same_folder_rename(fs: &dyn Fs) -> Result<(), String> {
    fs.rename_noreplace("a/b/c.txt", "a/b/c 2.txt")
        .map_err(io("rename"))?;
    put(fs, "a/b/c.txt", b"new")?;
    match fs.rename_noreplace("a/b/c 2.txt", "a/b/c.txt") {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        other => return Err(format!("expected AlreadyExists, got {other:?}")),
    }
    ensure(
        read(fs, "a/b/c.txt")? == b"new",
        "the existing file changed",
    )?;
    ensure(
        read(fs, "a/b/c 2.txt")? == b"hello world",
        "the renamed file changed",
    )
}

fn mtime(fs: &dyn Fs) -> Result<(), String> {
    let t = 1_700_000_000_123_000_000; // whole milliseconds
    fs.set_mtime("keep.txt", t).map_err(io("set mtime"))?;
    ensure(
        read(fs, "keep.txt")? == b"original",
        "set mtime changed content",
    )?;
    match fs.set_mtime("nope.txt", t) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        other => return Err(format!("set mtime of a missing file: {other:?}")),
    }
    if !fs.keeps_mtime() {
        return Ok(());
    }
    let got = fs.stat("keep.txt").map_err(io("stat"))?.map(|m| m.mtime);
    ensure(got == Some(t), &format!("mtime {got:?}, want {t}"))
}

fn removals(fs: &dyn Fs) -> Result<(), String> {
    ensure(fs.remove_owned("keep.txt").is_err(), "removed a user file")?;
    ensure(read(fs, "keep.txt")? == b"original", "user file damaged")?;
    let hist = ".syncmax/history/gone~1.txt";
    fs.rename_noreplace("a/b/c 2.txt", hist)
        .map_err(io("to history"))?;
    fs.remove_owned(hist).map_err(io("remove history"))?;
    ensure(
        fs.stat(hist).map_err(io("stat"))?.is_none(),
        "history file still there",
    )
}

fn clear_tmp(fs: &dyn Fs) -> Result<(), String> {
    let (tmp, f) = fs.create_temp().map_err(io("create temp"))?;
    drop(f);
    let hist = ".syncmax/history/kept~1.txt";
    put(fs, "to-keep.txt", b"k")?;
    fs.rename_noreplace("to-keep.txt", hist)
        .map_err(io("to history"))?;
    fs.clear_tmp().map_err(io("clear tmp"))?;
    ensure(
        fs.stat(&tmp).map_err(io("stat"))?.is_none(),
        "temp file survived",
    )?;
    ensure(read(fs, hist)? == b"k", "history file lost")?;
    // Temp files still work after a clear.
    put(fs, "after-clear.txt", b"ok")
}

fn prune(fs: &dyn Fs) -> Result<(), String> {
    put(fs, "d1/d2/f", b"1")?;
    fs.rename_noreplace("d1/d2/f", ".syncmax/history/f~1")
        .map_err(io("to history"))?;
    for d in ["d1/d2", "d1"] {
        ensure(
            fs.remove_empty_dir(d).map_err(io("prune"))?,
            "an emptied directory did not go",
        )?;
    }
    let seen = walk(fs)?;
    ensure(
        !seen.iter().any(|(p, _)| p.starts_with("d1")),
        "files left in d1",
    )?;
    put(fs, "d1/again", b"2").map_err(|e| format!("d1 not usable after prune: {e}"))
}

fn missing(fs: &dyn Fs) -> Result<(), String> {
    ensure(
        fs.stat("nope/none.txt").map_err(io("stat"))?.is_none(),
        "stat found a missing file",
    )?;
    match fs.open_read("nope/none.txt") {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("open of a missing file: {e}")),
        Ok(_) => Err("opened a missing file".into()),
    }
}

fn unicode(fs: &dyn Fs) -> Result<(), String> {
    let p = "Fotos/naïve café ü.txt";
    put(fs, p, "ü".as_bytes())?;
    ensure(read(fs, p)? == "ü".as_bytes(), "content differs")?;
    ensure(walk(fs)?.iter().any(|(q, _)| q == p), "walk lost the name")
}

/// [`Fs::place_temps`] keeps rule 1 for each file, however it runs them:
/// placed files land whole with their mtime, a taken place is never
/// replaced, and bytes that fail the check never reach a user path.
fn place_many(fs: &dyn Fs) -> Result<(), String> {
    put(fs, "placed/taken.txt", b"mine")?;
    let t = 1_700_000_000_456_000_000; // whole milliseconds
    let wanted = [
        ("placed/n0.txt", b"zero".as_slice(), Placed::Done),
        ("placed/deep/x/n1.txt", b"one", Placed::Done),
        ("placed/taken.txt", b"theirs", Placed::Taken),
        ("placed/n2.txt", b"two", Placed::Done),
        ("placed/bad.txt", b"bad", Placed::BadData),
        ("placed/deep/n3.txt", b"three", Placed::Done),
    ];
    let mut items = Vec::new();
    for (i, (to, data, _)) in wanted.iter().enumerate() {
        let (temp, mut f) = fs.create_temp().map_err(io("create temp"))?;
        f.write_at(0, data).map_err(io("write"))?;
        items.push(Placement {
            temp,
            file: f,
            to: (*to).to_string(),
            mtime: t + i as i64 * 1_000_000,
        });
    }
    let temps: Vec<String> = items.iter().map(|p| p.temp.clone()).collect();
    let check = |i: usize, mut r: Box<dyn crate::ReadSeek>| -> io::Result<bool> {
        let mut got = Vec::new();
        r.read_to_end(&mut got)?;
        Ok(got == wanted[i].1 && wanted[i].2 != Placed::BadData)
    };
    let results = fs.place_temps(items, &check);
    ensure(results.len() == wanted.len(), "one result per placement")?;
    for (i, ((to, data, want), r)) in wanted.iter().zip(results).enumerate() {
        let got = r.map_err(io(to))?;
        ensure(got == *want, &format!("{to}: {got:?}, want {want:?}"))?;
        match got {
            Placed::Done => {
                ensure(read(fs, to)? == *data, &format!("{to}: content differs"))?;
                let mtime = fs.stat(to).map_err(io("stat"))?.map(|m| m.mtime);
                let t_i = t + i as i64 * 1_000_000;
                ensure(
                    !fs.keeps_mtime() || mtime == Some(t_i),
                    &format!("{to}: mtime {mtime:?}, want {t_i}"),
                )?;
            }
            Placed::Taken | Placed::BadData => {
                ensure(read(fs, &temps[i])? == *data, "temp file changed")?;
                fs.remove_owned(&temps[i]).map_err(io("remove temp"))?;
            }
        }
    }
    ensure(
        read(fs, "placed/taken.txt")? == b"mine",
        "taken file replaced",
    )?;
    ensure(
        fs.stat("placed/bad.txt").map_err(io("stat"))?.is_none(),
        "bytes that failed the check were placed",
    )
}

/// The directories a walk meets.
fn walk_dirs(fs: &dyn Fs) -> Result<Vec<String>, String> {
    let mut dirs = Vec::new();
    fs.walk_except(
        &mut |d| {
            dirs.push(d.to_string());
            false
        },
        &mut |_| {},
    )
    .map_err(io("walk"))?;
    Ok(dirs)
}

fn already_exists(r: io::Result<()>, what: &str) -> Result<(), String> {
    match r {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        other => Err(format!("{what}: expected AlreadyExists, got {other:?}")),
    }
}

fn empty_dirs(fs: &dyn Fs) -> Result<(), String> {
    fs.make_dir("new/inner").map_err(io("make"))?;
    ensure(fs.is_dir("new/inner").map_err(io("is_dir"))?, "not made")?;
    ensure(
        !fs.is_dir("keep.txt").map_err(io("is_dir"))?,
        "a file counts as a folder",
    )?;
    ensure(
        !fs.is_dir("nope").map_err(io("is_dir"))?,
        "a missing folder is there",
    )?;
    let seen = walk_dirs(fs)?;
    ensure(
        seen.iter().any(|d| d == "new/inner"),
        &format!("the walk met {seen:?}"),
    )?;
    already_exists(fs.make_dir("new/inner"), "make over a folder")?;
    already_exists(fs.make_dir("keep.txt"), "make over a file")?;
    put(fs, "new/file", b"1")?;
    let gone = |d: &str| fs.remove_empty_dir(d).map_err(io("remove"));
    ensure(gone("new/inner")?, "an empty folder stayed")?;
    ensure(!gone("new/inner")?, "a missing folder was removed")?;
    ensure(!gone("new")?, "a folder with a file in it was removed")?;
    ensure(read(fs, "new/file")? == b"1", "the file in it is gone")
}

fn move_dir(fs: &dyn Fs) -> Result<(), String> {
    put(fs, "trip/a.txt", b"a")?;
    put(fs, "trip/sub/b.txt", b"b")?;
    fs.make_dir("trip/none").map_err(io("make"))?;
    put(fs, "other/keep", b"mine")?;
    already_exists(fs.move_dir_noreplace("trip", "other"), "onto a folder")?;
    already_exists(fs.move_dir_noreplace("trip", "keep.txt"), "onto a file")?;
    let whole = |at: &str| -> Result<(), String> {
        ensure(read(fs, &format!("{at}/a.txt"))? == b"a", "a.txt differs")?;
        ensure(
            read(fs, &format!("{at}/sub/b.txt"))? == b"b",
            "b.txt differs",
        )?;
        let none = format!("{at}/none");
        ensure(fs.is_dir(&none).map_err(io("is_dir"))?, "empty folder lost")
    };
    whole("trip")?;
    ensure(read(fs, "other/keep")? == b"mine", "the target changed")?;
    // A new name, another folder, and both at once.
    for (from, to) in [
        ("trip", "trip 2"),
        ("trip 2", "far/away/trip 2"),
        ("far/away/trip 2", "other/Goa"),
    ] {
        let before = fs.stat(&format!("{from}/a.txt")).map_err(io("stat"))?;
        fs.move_dir_noreplace(from, to).map_err(io(to))?;
        whole(to)?;
        ensure(
            !fs.is_dir(from).map_err(io("is_dir"))?,
            "the old one stayed",
        )?;
        let after = fs.stat(&format!("{to}/a.txt")).map_err(io("stat"))?;
        ensure(
            before.map(|m| m.mtime) == after.map(|m| m.mtime),
            "a file in it got another date",
        )?;
    }
    match fs.move_dir_noreplace("nope", "nope 2") {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => Err(format!("moved a missing folder: {other:?}")),
    }
}
