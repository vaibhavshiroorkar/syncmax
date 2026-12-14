use std::fs;
use std::io::Write;
use std::path::Path;

use iroh_base::{PublicKey, SecretKey, Signature};
use rand::RngCore;
use syncmax_chunker::ChunkKey;
use syncmax_types::DeviceId;

use crate::{Error, Result};

/// BLAKE3 derive-key context for the chunk-id key. Changing it changes
/// every chunk id, so it is fixed for the life of the format.
const CHUNK_KEY_CONTEXT: &str = "syncmax 2026-12-14 chunk id key v1";

/// A device's Ed25519 key pair.
pub struct DeviceKey(SecretKey);

impl DeviceKey {
    pub fn generate() -> Self {
        Self(SecretKey::generate())
    }

    pub fn from_bytes(b: &[u8; 32]) -> Self {
        Self(SecretKey::from_bytes(b))
    }

    pub fn to_bytes(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    pub fn id(&self) -> DeviceId {
        DeviceId(*self.0.public().as_bytes())
    }

    /// The key in the form iroh takes.
    pub fn secret(&self) -> &SecretKey {
        &self.0
    }

    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        self.0.sign(msg).to_bytes()
    }

    /// Load the key at `path`, or make one and write it there. The file is
    /// created new, so an existing key is never overwritten.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        match fs::read(path) {
            Ok(b) => {
                let b: [u8; 32] = b.try_into().map_err(|_| {
                    Error::KeyFile(path.display().to_string(), "not 32 bytes".into())
                })?;
                Ok(Self::from_bytes(&b))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let key = Self::generate();
                if let Some(dir) = path.parent() {
                    fs::create_dir_all(dir)?;
                }
                let mut f = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)?;
                f.write_all(&key.to_bytes())?;
                f.sync_all()?;
                Ok(key)
            }
            Err(e) => Err(e.into()),
        }
    }
}

/// True if `sig` is `device`'s signature over `msg`.
pub fn verify(device: &DeviceId, msg: &[u8], sig: &[u8; 64]) -> bool {
    let Ok(key) = PublicKey::from_bytes(device.as_bytes()) else {
        return false;
    };
    key.verify(msg, &Signature::from_bytes(sig)).is_ok()
}

/// A folder's 256-bit key. Whoever holds it can read the folder.
#[derive(Clone, PartialEq, Eq)]
pub struct FolderKey(pub [u8; 32]);

impl FolderKey {
    pub fn generate() -> Self {
        let mut k = [0; 32];
        rand::rng().fill_bytes(&mut k);
        Self(k)
    }

    /// The key for chunk ids: keyed BLAKE3 under it, so ids cannot be
    /// matched against hashes of public files (SECURITY, risk 2).
    pub fn chunk_key(&self) -> ChunkKey {
        ChunkKey(blake3::derive_key(CHUNK_KEY_CONTEXT, &self.0))
    }
}

impl std::fmt::Debug for FolderKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FolderKey(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_verify_only_for_their_key_and_message() {
        let a = DeviceKey::generate();
        let b = DeviceKey::generate();
        let sig = a.sign(b"hello");
        assert!(verify(&a.id(), b"hello", &sig));
        assert!(!verify(&a.id(), b"hellp", &sig));
        assert!(!verify(&b.id(), b"hello", &sig));
    }

    #[test]
    fn key_file_round_trips_and_is_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("syncmax-key-{}", std::process::id()));
        let path = dir.join("device.key");
        let _ = fs::remove_dir_all(&dir);
        let first = DeviceKey::load_or_create(&path).unwrap();
        let again = DeviceKey::load_or_create(&path).unwrap();
        assert_eq!(first.id(), again.id());
        fs::write(&path, b"short").unwrap();
        assert!(matches!(
            DeviceKey::load_or_create(&path),
            Err(Error::KeyFile(..))
        ));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn chunk_key_depends_on_the_folder_key() {
        let a = FolderKey([1; 32]);
        let b = FolderKey([2; 32]);
        assert_ne!(a.chunk_key().0, b.chunk_key().0);
        assert_eq!(a.chunk_key().0, FolderKey([1; 32]).chunk_key().0);
        assert_ne!(a.chunk_key().0, a.0, "derived, not the folder key itself");
    }
}
