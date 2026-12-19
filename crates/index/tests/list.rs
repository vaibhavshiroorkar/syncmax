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

fn files(ix: &Index, dir: &str, after: Option<&str>, limit: usize) -> Vec<String> {
    ix.list_files(dir, after, limit)
        .unwrap()
        .into_iter()
        .map(|r| r.entry.path)
        .collect()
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

fn base(p: &str) -> String {
    p.rsplit('/').next().unwrap().to_string()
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
    assert_eq!(
        files(&ix, "", None, 100),
        ["B.txt", "a.txt", "docs.txt", "top.txt"]
    );
    // "gone" holds only a tombstone, so it is not listed.
    assert_eq!(
        ix.list_dirs("", None, 100).unwrap(),
        ["caf\u{e9}", "docs-old", "docs"]
    );
}

#[test]
fn a_subdirectory_lists_only_its_direct_children() {
    let ix = sample();
    assert_eq!(
        files(&ix, "docs", None, 100),
        ["docs/one.txt", "docs/two.txt"]
    );
    assert_eq!(ix.list_dirs("docs", None, 100).unwrap(), ["deep", "sub-a"]);
    assert_eq!(ix.list_dirs("docs/deep", None, 100).unwrap(), ["x"]);
    assert!(files(&ix, "docs/deep", None, 100).is_empty());
    // A non-ASCII prefix: substr counts characters.
    assert_eq!(files(&ix, "caf\u{e9}", None, 10), ["caf\u{e9}/menu.txt"]);
    assert_eq!(ix.list_dirs("caf\u{e9}", None, 10).unwrap(), ["sous"]);
    assert!(ix.list_dirs("nothing", None, 10).unwrap().is_empty());
}

#[test]
fn pages_of_one_give_the_same_list() {
    let ix = sample();
    for dir in ["", "docs", "caf\u{e9}"] {
        let whole = files(&ix, dir, None, 100);
        let paged = all_pages(1, |after, n| files(&ix, dir, after, n), |p| base(p));
        assert_eq!(paged, whole, "{dir}");
        let whole = ix.list_dirs(dir, None, 100).unwrap();
        let paged = all_pages(
            1,
            |after, n| ix.list_dirs(dir, after, n).unwrap(),
            |d: &String| d.clone(),
        );
        assert_eq!(paged, whole, "{dir}");
    }
}

/// Tombstones between live files do not end a page early.
#[test]
fn tombstones_do_not_shorten_a_page() {
    let ix = Index::open_memory("list_tombstones").unwrap();
    for i in 0..10 {
        put(&ix, &format!("f{i}"), false);
    }
    for i in 0..8 {
        put(&ix, &format!("f{i}"), true);
    }
    assert_eq!(files(&ix, "", None, 2), ["f8", "f9"]);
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
    assert_eq!(files(&ix, "", None, 200), ["readme.txt"]);
    assert_eq!(ix.list_dirs("", None, 200).unwrap(), ["flat", "photos"]);
    let top = t.elapsed();
    let t = std::time::Instant::now();
    assert_eq!(ix.list_dirs("photos", None, 200).unwrap().len(), 200);
    let dirs = t.elapsed();
    let t = std::time::Instant::now();
    let page = files(&ix, "flat", Some("f010000.txt"), 200);
    assert_eq!(page.first().map(String::as_str), Some("flat/f010001.txt"));
    let deep = t.elapsed();
    println!("top {top:?}, 200 subdirectories {dirs:?}, a page of a flat folder {deep:?}");
    for d in [top, dirs, deep] {
        assert!(d < std::time::Duration::from_millis(100), "{d:?}");
    }
}
