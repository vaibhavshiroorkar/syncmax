//! Two devices that are never online together converge through a store,
//! and the store never holds a file name or content in the clear.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

use rand::SeedableRng;
use rand::rngs::StdRng;
use syncmax_crypto::{DeviceKey, FolderKey};
use syncmax_engine::{Config, Engine, Frame};
use syncmax_fs::MemFs;
use syncmax_index::Index;
use syncmax_store::{Cache, CloudConfig, CloudPeer, MemStore, Store, Timing};
use syncmax_types::{DeviceId, FolderId};

const SEC: i64 = 1_000_000_000;

struct Dev {
    fs: MemFs,
    engine: Engine<MemFs>,
    peer: CloudPeer,
}

fn device(n: u8, keys: &[DeviceKey], store: &MemStore, folder_key: &FolderKey) -> Dev {
    let folder = FolderId([7; 16]);
    let key = &keys[n as usize];
    let names: BTreeMap<DeviceId, String> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.id(), format!("d{i}")))
        .collect();
    let cfg = Config {
        device: key.id(),
        folder,
        chunk_key: folder_key.chunk_key(),
        device_names: names,
        windows_names: false,
        retention: syncmax_engine::DEFAULT_RETENTION,
    };
    let fs = MemFs::new();
    fs.set_clock(1_800_000_000 * SEC);
    // Each device gets its own in-memory databases, across tests too.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let k = NEXT.fetch_add(1, Ordering::Relaxed);
    let db = format!("two-devices-{}-{k}", std::process::id());
    let engine = Engine::create(cfg, fs.clone(), Index::open_memory(&db).unwrap()).unwrap();
    let cc = CloudConfig {
        folder,
        folder_key: folder_key.clone(),
        store_name: "mem".into(),
        members: keys.iter().map(DeviceKey::id).collect::<BTreeSet<_>>(),
        timing: Timing::default(),
        gc: false,
        unsafe_gc: false,
    };
    let cache = Cache::open_memory(&format!("{db}-cloud")).unwrap();
    let peer = CloudPeer::new(
        cc,
        DeviceKey::from_bytes(&key.to_bytes()),
        Box::new(store.handle(n as usize)),
        cache,
        StdRng::seed_from_u64(u64::from(n)),
    )
    .unwrap();
    Dev { fs, engine, peer }
}

/// Run one device against the store until nothing moves.
fn session(d: &mut Dev, now: &mut i64) {
    assert!(
        try_session(d, now),
        "session did not settle: {:?} {:?}",
        d.engine.status().unwrap(),
        d.peer.status()
    );
}

/// Run one device against the store for at most 500 rounds. Returns
/// whether it settled.
fn try_session(d: &mut Dev, now: &mut i64) -> bool {
    let vid = d.peer.peer_id();
    let mut to_engine = vec![d.peer.connected().unwrap()];
    let mut to_peer: Vec<Frame> = d.engine.connected(vid).unwrap();
    let mut quiet = 0;
    for _ in 0..500 {
        *now += SEC;
        d.fs.set_clock(*now);
        d.engine.scan(*now).unwrap();
        let moved = !to_engine.is_empty() || !to_peer.is_empty();
        for f in to_peer.drain(..) {
            to_engine.extend(d.peer.handle(f).unwrap());
        }
        for (to, f) in d.engine.poll(*now).unwrap() {
            assert_eq!(to, vid);
            to_engine.extend(d.peer.handle(f).unwrap());
        }
        to_engine.extend(d.peer.work(*now).unwrap());
        for f in to_engine.drain(..) {
            to_peer.extend(d.engine.handle(vid, f, *now).unwrap());
        }
        let idle = d.engine.status().unwrap().idle && !d.peer.status().uploading;
        quiet = if idle && !moved && to_peer.is_empty() {
            quiet + 1
        } else {
            0
        };
        if quiet >= 3 {
            break;
        }
    }
    d.engine.disconnected(vid);
    d.peer.disconnected();
    quiet >= 3
}

fn digest(fs: &MemFs) -> BTreeMap<String, String> {
    fs.user_files()
        .into_iter()
        .map(|(p, d)| (p, blake3::hash(&d).to_hex()[..12].to_string()))
        .collect()
}

fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof()
        .fill(&mut out);
    out
}

#[test]
fn devices_never_online_together_converge_through_the_store() {
    let keys: Vec<DeviceKey> = (1..=2u8).map(|i| DeviceKey::from_bytes(&[i; 32])).collect();
    let folder_key = FolderKey([42; 32]);
    let store = MemStore::new(1);
    let mut a = device(0, &keys, &store, &folder_key);
    let mut b = device(1, &keys, &store, &folder_key);
    let mut now = 1_800_000_000 * SEC;

    let secret_name = "secret-plan-name.txt";
    let secret = b"THE SECRET CONTENT THAT THE STORE MUST NEVER SEE".repeat(100);
    a.fs.user_write(secret_name, &secret);
    a.fs.user_write("dir/big.bin", &noise(1, 900_000));
    session(&mut a, &mut now);
    assert!(store.snapshot().keys().any(|p| p.contains("/packs/")));

    session(&mut b, &mut now);
    assert_eq!(digest(&b.fs), digest(&a.fs), "b got a's files");

    // b edits the big file a little and deletes the other; a catches up.
    let mut big = b.fs.user_files()["dir/big.bin"].clone();
    big[400_000..400_100].copy_from_slice(&[0xee; 100]);
    b.fs.user_write("dir/big.bin", &big);
    b.fs.user_delete(secret_name);
    let before = store.stats().put_bytes;
    session(&mut b, &mut now);
    let edit_bytes = store.stats().put_bytes - before;
    eprintln!("a 100-byte edit in a 900 KB file uploaded {edit_bytes} bytes");
    assert!(
        edit_bytes < 300_000,
        "a small edit uploads little: {edit_bytes}"
    );
    session(&mut a, &mut now);
    assert_eq!(digest(&a.fs), digest(&b.fs));
    assert!(!a.fs.user_files().contains_key(secret_name));

    // Both edit the same file while apart: both versions survive.
    a.fs.user_write("c.txt", b"from a");
    b.fs.user_write("c.txt", b"from b");
    session(&mut a, &mut now);
    session(&mut b, &mut now);
    session(&mut a, &mut now);
    session(&mut b, &mut now);
    assert_eq!(digest(&a.fs), digest(&b.fs));
    let contents: BTreeSet<Vec<u8>> = a.fs.user_files().into_values().collect();
    assert!(contents.contains(b"from a".as_slice()) && contents.contains(b"from b".as_slice()));

    // The store never saw a name or content in the clear.
    for (path, data) in store.snapshot() {
        assert!(!path.contains("secret"), "{path}");
        for needle in [
            secret_name.as_bytes(),
            b"dir/big.bin",
            &secret[..40],
            b"from a",
        ] {
            assert!(
                !data.windows(needle.len()).any(|w| w == needle),
                "{path} holds plaintext"
            );
        }
    }
    let total = store.total_bytes();
    assert!(total > 900_000, "{total}");
    let _ = store.list("").unwrap();
}

/// A pack write that fails (a transient store error) must not leave its
/// chunks marked as uploaded: the segment would name chunks in no pack.
/// Found by the simulator (I6, seed 61 of `--cloud alone --gc 2`).
#[test]
fn a_failed_pack_write_does_not_lose_its_chunks() {
    for seed in 0..12 {
        let keys: Vec<DeviceKey> = (1..=2u8).map(|i| DeviceKey::from_bytes(&[i; 32])).collect();
        let folder_key = FolderKey([43; 32]);
        let store = MemStore::new(seed);
        let mut a = device(0, &keys, &store, &folder_key);
        let mut b = device(1, &keys, &store, &folder_key);
        let mut now = 1_800_000_000 * SEC;
        for i in 0..6 {
            a.fs.user_write(&format!("f{i}.bin"), &noise(10 + i, 200_000));
        }
        store.set_faults(syncmax_store::Faults {
            error_rate: 0.3,
            ..Default::default()
        });
        try_session(&mut a, &mut now);
        store.set_faults(syncmax_store::Faults::default());
        now += 600 * SEC; // past the longest backoff
        session(&mut a, &mut now);
        session(&mut b, &mut now);
        assert_eq!(
            digest(&b.fs),
            digest(&a.fs),
            "seed {seed}: b got every file"
        );
    }
}
