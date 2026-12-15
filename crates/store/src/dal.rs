//! Real storage through Apache OpenDAL (D6, D12): local disk, WebDAV, S3
//! and S3-compatible (R2, B2, MinIO), Google Drive, OneDrive. OpenDAL is
//! async; this store owns a small current-thread runtime and blocks on it,
//! so it must be used from a plain thread, never from inside another
//! runtime (the daemon's cloud thread is one).

use std::future::IntoFuture;

use opendal::{ErrorKind, Operator};

use crate::store::{ObjMeta, Store, StoreError, StoreResult};

pub struct OpenDalStore {
    op: Operator,
    rt: tokio::runtime::Runtime,
    /// Scheme name, for messages.
    pub scheme: String,
}

fn err(e: opendal::Error) -> StoreError {
    if e.kind() == ErrorKind::NotFound {
        StoreError::NotFound(e.to_string())
    } else {
        StoreError::Other(e.to_string())
    }
}

impl OpenDalStore {
    /// `scheme` is an OpenDAL scheme (`fs`, `webdav`, `s3`, `gdrive`,
    /// `onedrive`); `options` are that service's options, `root` among them.
    pub fn new(
        scheme: &str,
        options: impl IntoIterator<Item = (String, String)>,
    ) -> StoreResult<Self> {
        let op = Operator::via_iter(scheme, options)
            .map_err(|e| StoreError::Other(format!("open {scheme} store: {e}")))?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| StoreError::Other(format!("store runtime: {e}")))?;
        Ok(Self {
            op,
            rt,
            scheme: scheme.to_string(),
        })
    }
}

impl Store for OpenDalStore {
    fn list(&self, prefix: &str) -> StoreResult<Vec<ObjMeta>> {
        let entries = self.rt.block_on(async {
            match self.op.list_with(prefix).recursive(true).await {
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
                other => other,
            }
        });
        // Disk and WebDAV lists show directories too; S3 does not (D12).
        Ok(entries
            .map_err(err)?
            .into_iter()
            .filter(|e| !e.path().ends_with('/') && !e.metadata().is_dir())
            .map(|e| ObjMeta {
                path: e.path().to_string(),
                size: e.metadata().content_length(),
            })
            .collect())
    }

    fn get(&self, path: &str) -> StoreResult<Vec<u8>> {
        let b = self.rt.block_on(self.op.read(path)).map_err(err)?;
        Ok(b.to_vec())
    }

    fn get_range(&self, path: &str, off: u64, len: u64) -> StoreResult<Vec<u8>> {
        let b = self
            .rt
            .block_on(self.op.read_with(path).range(off..off + len).into_future())
            .map_err(err)?;
        if b.len() as u64 != len {
            return Err(StoreError::Other(format!(
                "{path}: asked for {len} bytes at {off}, got {}",
                b.len()
            )));
        }
        Ok(b.to_vec())
    }

    fn put(&self, path: &str, data: &[u8]) -> StoreResult<()> {
        self.rt
            .block_on(self.op.write(path, data.to_vec()))
            .map(|_| ())
            .map_err(err)
    }

    fn delete(&self, path: &str) -> StoreResult<()> {
        match self.rt.block_on(self.op.delete(path)) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(err(e)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_disk_round_trips_and_lists_objects_only() {
        let dir = std::env::temp_dir().join(format!("syncmax-dal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.to_string_lossy().to_string();
        let s = OpenDalStore::new("fs", [("root".to_string(), root)]).unwrap();
        assert!(
            s.list("a/").unwrap().is_empty(),
            "missing prefix lists empty"
        );
        s.put("a/b/c.pack", b"hello world").unwrap();
        s.put("a/d.seg", b"x").unwrap();
        assert_eq!(s.get("a/b/c.pack").unwrap(), b"hello world");
        assert_eq!(s.get_range("a/b/c.pack", 6, 5).unwrap(), b"world");
        let mut paths: Vec<String> = s.list("a/").unwrap().into_iter().map(|m| m.path).collect();
        paths.sort();
        assert_eq!(paths, ["a/b/c.pack", "a/d.seg"]);
        s.delete("a/d.seg").unwrap();
        s.delete("a/d.seg").unwrap();
        assert!(matches!(s.get("a/d.seg"), Err(StoreError::NotFound(_))));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
