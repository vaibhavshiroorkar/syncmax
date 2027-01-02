//! Listing one directory of the index, page by page (the app's files list,
//! D24).

use syncmax_index::Index;
use syncmax_types::{DeviceId, Entry, VersionVector};

const DEV: DeviceId = DeviceId([1; 32]);

fn put(ix: &Index, path: &str, deleted: bool) {
    let e = Entry {
        path: path.into(),
        size: if deleted { 0 } else { 7 },
        mtime: 5,
        version: VersionVector::new().bumped(DEV),
        deleted,
        origin: DEV,
        list_hash: [0; 32],
        chunk_count: 0,
    };
    ix.put_file(&e, None, None, &[]).unwrap();
}

fn files(ix: &Index, dir: &str) -> Vec<String> {
    let found = ix.list_files(dir).unwrap();
    assert!(found.iter().all(|f| (f.size, f.mtime) == (7, 5)));
    found.into_iter().map(|f| f.path).collect()
}

fn search(ix: &Index, dir: &str, text: &str) -> Vec<String> {
    let found = ix.search_files(dir, |p| p.contains(text)).unwrap();
    found.into_iter().map(|f| f.path).collect()
}

/// Every page of a listing, joined, with pages of `n`.
fn all_pages<T: Clone>(
    n: usize,
    mut page: impl FnMut(Option<&str>, usize) -> Vec<T>,
    name: impl Fn(&T) -> String,
) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    loop {
        let after = out.last().map(&name);
        let got = page(after.as_deref(), n);
        let done = got.len() < n;
        out.extend(got);
        if done {
            return out;
        }
    }
}

fn sample() -> Index {
    let ix = Index::open_memory(&format!("list_{}", rand_name())).unwrap();
    for p in [
        "top.txt",
        "a.txt",
        "docs/one.txt",
        "docs/two.txt",
        "docs/deep/x/y.txt",
        "docs-old/z.txt",
        "docs.txt",
        "docs/sub-a/k.txt",
        "gone/only.txt",
        "docs/removed.txt",
        "B.txt",
        "caf\u{e9}/menu.txt",
        "caf\u{e9}/sous/plat.txt",
    ] {
        put(&ix, p, false);
    }
    for p in ["gone/only.txt", "docs/removed.txt"] {
        put(&ix, p, true);
    }
    ix
}

fn rand_name() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

#[test]
fn the_top_lists_its_own_files_and_live_subdirectories() {
    let ix = sample();
    assert_eq!(files(&ix, ""), ["B.txt", "a.txt", "docs.txt", "top.txt"]);
    // "gone" holds only a tombstone, so it is not listed.
    assert_eq!(
        ix.list_dirs("", None, 100).unwrap(),
        ["caf\u{e9}", "docs-old", "docs"]
    );
}

#[test]
fn a_subdirectory_lists_only_its_direct_children() {
    let ix = sample();
    assert_eq!(files(&ix, "docs"), ["docs/one.txt", "docs/two.txt"]);
    assert_eq!(ix.list_dirs("docs", None, 100).unwrap(), ["deep", "sub-a"]);
    assert_eq!(ix.list_dirs("docs/deep", None, 100).unwrap(), ["x"]);
    assert!(files(&ix, "docs/deep").is_empty());
    // A non-ASCII prefix: substr counts characters.
    assert_eq!(files(&ix, "caf\u{e9}"), ["caf\u{e9}/menu.txt"]);
    assert_eq!(ix.list_dirs("caf\u{e9}", None, 10).unwrap(), ["sous"]);
    assert!(ix.list_dirs("nothing", None, 10).unwrap().is_empty());
}

/// An empty folder is an entry of its own (D57): listed as a folder, and
/// never as the file it is stored as.
#[test]
fn an_empty_folder_is_a_folder_and_not_a_file() {
    use syncmax_types::dir_mark;
    let ix = sample();
    for dir in ["empty", "docs", "left/inner"] {
        put(&ix, &dir_mark(dir), false);
    }
    put(&ix, &dir_mark("gone"), true);
    assert_eq!(
        ix.list_dirs("", None, 100).unwrap(),
        ["caf\u{e9}", "docs-old", "docs", "empty", "left"]
    );
    assert_eq!(ix.list_dirs("left", None, 100).unwrap(), ["inner"]);
    assert!(files(&ix, "empty").is_empty());
    assert_eq!(files(&ix, "docs"), ["docs/one.txt", "docs/two.txt"]);
    assert!(search(&ix, "", "folder").is_empty());
    for (dir, live, file) in [
        ("empty", true, false),
        ("left", true, false),
        ("docs", true, true),
        ("docs/deep", true, true),
        ("gone", false, false),
    ] {
        assert_eq!(ix.any_live_in(dir).unwrap(), live, "{dir}");
        assert_eq!(ix.any_file_in(dir, true).unwrap(), file, "{dir}");
    }
    assert_eq!(ix.live_file_count().unwrap(), 11);
}

#[test]
fn pages_of_one_subdirectory_give_the_same_list() {
    let ix = sample();
    for dir in ["", "docs", "caf\u{e9}"] {
        let whole = ix.list_dirs(dir, None, 100).unwrap();
        let paged = all_pages(
            1,
            |after, n| ix.list_dirs(dir, after, n).unwrap(),
            |d: &String| d.clone(),
        );
        assert_eq!(paged, whole, "{dir}");
    }
}

#[test]
fn search_finds_live_files_at_any_depth_below_the_directory() {
    let ix = sample();
    assert_eq!(
        search(&ix, "", "o"),
        [
            "caf\u{e9}/sous/plat.txt",
            "docs-old/z.txt",
            "docs.txt",
            "docs/deep/x/y.txt",
            "docs/one.txt",
            "docs/sub-a/k.txt",
            "docs/two.txt",
            "top.txt",
        ]
    );
    // Only the part below the directory is matched, not its own name.
    assert_eq!(search(&ix, "docs", "docs"), [""; 0]);
    assert_eq!(search(&ix, "docs", "sub-a"), ["docs/sub-a/k.txt"]);
    assert_eq!(
        search(&ix, "caf\u{e9}", "plat"),
        ["caf\u{e9}/sous/plat.txt"]
    );
    assert_eq!(search(&ix, "", "removed"), [""; 0], "a tombstone");
}

/// The plan's target is a million files per folder. A page of the top of
/// such a folder must not read the subdirectory that holds them. Run with
/// `cargo test --release -p syncmax-index --test list -- --ignored`.
#[test]
#[ignore = "builds a million-row index, about a minute"]
fn a_page_of_a_million_file_folder_is_fast() {
    let ix = Index::open_memory("list_million").unwrap();
    ix.tx(|ix| -> syncmax_index::Result<()> {
        for i in 0..1_000_000u32 {
            put(ix, &format!("photos/{:03}/img{i:07}.jpg", i % 1000), false);
        }
        for i in 0..20_000u32 {
            put(ix, &format!("flat/f{i:06}.txt"), false);
        }
        put(ix, "readme.txt", false);
        Ok(())
    })
    .unwrap();
    let t = std::time::Instant::now();
    assert_eq!(files(&ix, ""), ["readme.txt"]);
    assert_eq!(ix.list_dirs("", None, 200).unwrap(), ["flat", "photos"]);
    let top = t.elapsed();
    let t = std::time::Instant::now();
    assert_eq!(ix.list_dirs("photos", None, 200).unwrap().len(), 200);
    let dirs = t.elapsed();
    let t = std::time::Instant::now();
    assert_eq!(files(&ix, "flat").len(), 20_000);
    let flat = t.elapsed();
    let t = std::time::Instant::now();
    assert_eq!(search(&ix, "", "img0123456").len(), 1);
    let one = t.elapsed();
    let t = std::time::Instant::now();
    assert_eq!(search(&ix, "", "img").len(), 1_000_000);
    let every = t.elapsed();
    println!(
        "top {top:?}, 200 subdirectories {dirs:?}, 20,000 files in one {flat:?}, \
         search with one match {one:?}, with a million {every:?}"
    );
    for d in [top, dirs, flat] {
        assert!(d < std::time::Duration::from_millis(100), "{d:?}");
    }
    assert!(one < std::time::Duration::from_secs(1), "{one:?}");
}

/// A version of `path` that waits to be applied; returns its need.
fn need(ix: &Index, path: &str, deleted: bool) -> i64 {
    let e = Entry {
        path: path.into(),
        size: 7,
        mtime: 5,
        version: VersionVector::new().bumped(DEV).bumped(DEV),
        deleted,
        origin: DEV,
        list_hash: [0; 32],
        chunk_count: 0,
    };
    ix.put_need(&DEV, &e, None, None).unwrap()
}

/// D45: new files on their way are listed apart from those here. Not a
/// newer version of one that is here, a delete, or one held back.
#[test]
fn only_new_files_that_will_be_applied_are_arriving() {
    let ix = Index::open_memory("list_arriving").unwrap();
    put(&ix, "here.txt", false);
    put(&ix, "deleted.txt", true);
    need(&ix, "here.txt", false);
    need(&ix, "deleted.txt", false);
    need(&ix, "gone.txt", true);
    need(&ix, "new.txt", false);
    need(&ix, "docs/deep/a.txt", false);
    need(&ix, "docs/b.txt", false);
    ix.hold_need(need(&ix, "held.txt", false)).unwrap();
    ix.hold_ignored_need(need(&ix, "junk/x.tmp", false))
        .unwrap();

    let paths = |dir: &str| -> Vec<String> {
        let found = ix.arriving_files(dir).unwrap();
        found.into_iter().map(|f| f.path).collect()
    };
    // Deleted here, and back from the other device: new again.
    assert_eq!(paths(""), ["deleted.txt", "new.txt"]);
    assert_eq!(paths("docs"), ["docs/b.txt"]);
    assert_eq!(ix.arriving_dirs("").unwrap(), ["docs"]);
    assert_eq!(ix.arriving_dirs("docs").unwrap(), ["deep"]);
    let found = ix.search_arriving("", |p| p.contains("txt")).unwrap();
    assert_eq!(found.len(), 4);
    // The list of files here does not change.
    assert_eq!(files(&ix, ""), ["here.txt"]);
}
