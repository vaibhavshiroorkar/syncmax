use syncmax_index::{Delta, Index};
use syncmax_types::{ChunkId, ChunkRef, DeviceId, Entry, VersionVector};

const DEV: DeviceId = DeviceId([1; 32]);

fn chunk(b: u8, len: u32) -> ChunkRef {
    ChunkRef {
        id: ChunkId([b; 32]),
        len,
    }
}

fn entry(path: &str, hash: u8) -> Entry {
    Entry {
        path: path.into(),
        size: 30,
        mtime: 5,
        version: VersionVector::new().bumped(DEV),
        deleted: false,
        origin: DEV,
        list_hash: [hash; 32],
        chunk_count: 2,
    }
}

#[test]
fn files_get_sequences_and_chunk_rows() {
    let ix = Index::open_memory("files_seq").unwrap();
    let a = ix
        .put_file(&entry("a", 1), None, None, &[chunk(1, 10), chunk(2, 20)])
        .unwrap();
    let delta = Delta {
        base_path: "a".into(),
        base_hash: [1; 32],
        start: 0,
        removed: 0,
        added: 0,
    };
    let b = ix
        .put_file(
            &entry("b", 1),
            Some(DEV),
            Some(&delta),
            &[chunk(1, 10), chunk(2, 20)],
        )
        .unwrap();
    assert_eq!((a.seq, b.seq), (1, 2));
    assert_eq!(ix.local_seq().unwrap(), 2);
    assert_eq!(b.delta, Some(delta));
    assert_eq!(b.source, Some(DEV));
    let since: Vec<_> = ix
        .files_since(1, 10)
        .unwrap()
        .into_iter()
        .map(|r| r.entry.path)
        .collect();
    assert_eq!(since, ["b"]);
    let locs = ix.chunk_locations(&ChunkId([2; 32]), 10).unwrap();
    assert_eq!(locs.len(), 2);
    assert!(locs.iter().all(|l| l.offset == 10 && l.len == 20));
    // Rewriting a path replaces its row and chunks and takes a new sequence.
    let a2 = ix
        .put_file(&entry("a", 3), None, None, &[chunk(3, 5)])
        .unwrap();
    assert_eq!(a2.seq, 3);
    assert_eq!(ix.file_chunks(a2.id).unwrap(), [chunk(3, 5)]);
    assert_eq!(ix.chunk_locations(&ChunkId([2; 32]), 10).unwrap().len(), 1);
}

#[test]
fn history_holds_lists_and_chunks() {
    let ix = Index::open_memory("history").unwrap();
    let e = entry("doc", 9);
    let id = ix
        .add_history(&e, ".syncmax/history/doc~1", &[chunk(9, 7)], 100, "deleted")
        .unwrap();
    assert_eq!(ix.list_by_hash(&[9; 32]).unwrap(), Some(vec![chunk(9, 7)]));
    let loc = &ix.chunk_locations(&ChunkId([9; 32]), 5).unwrap()[0];
    assert_eq!(loc.path, ".syncmax/history/doc~1");
    assert_eq!(ix.history(Some("doc")).unwrap()[0].entry, e);
    assert_eq!(ix.history_before(101).unwrap().len(), 1);
    assert!(ix.history_before(100).unwrap().is_empty());
    ix.remove_history(id).unwrap();
    assert!(ix.list_by_hash(&[9; 32]).unwrap().is_none());
}

#[test]
fn needs_replace_by_path_and_take_lists_later() {
    let ix = Index::open_memory("needs").unwrap();
    ix.put_need(&DEV, &entry("x", 1), None, Some(&[chunk(1, 1)]))
        .unwrap();
    let id = ix.put_need(&DEV, &entry("x", 2), None, None).unwrap();
    assert_eq!(ix.need_count().unwrap(), 1);
    let n = ix.get_need("x").unwrap().unwrap();
    assert!(!n.has_list);
    assert_eq!(n.entry.list_hash, [2; 32]);
    ix.set_need_list(id, &[chunk(4, 4)]).unwrap();
    assert!(ix.needs(10).unwrap()[0].has_list);
    assert_eq!(ix.need_chunks(id).unwrap(), [chunk(4, 4)]);
    ix.remove_need("x").unwrap();
    assert_eq!(ix.need_count().unwrap(), 0);
}

#[test]
fn failed_transaction_rolls_back_and_memory_index_survives_reopen() {
    let keeper = Index::open_memory("rollback").unwrap();
    let id = keeper.index_id().unwrap();
    let r: Result<(), syncmax_index::DbError> = keeper.tx(|ix| {
        ix.put_file(&entry("gone", 1), None, None, &[])?;
        Err(syncmax_index::DbError::InvalidQuery)
    });
    assert!(r.is_err());
    assert!(keeper.get_file("gone").unwrap().is_none());
    keeper.tx(|ix| ix.set_peer_progress(&DEV, 7, 42)).unwrap();
    let again = Index::open_memory("rollback").unwrap();
    assert_eq!(again.index_id().unwrap(), id);
    assert_eq!(again.peer_progress(&DEV).unwrap(), Some((7, 42)));
}
