//! Encryption and signatures for everything the store holds (D7: standard
//! constructions only). XChaCha20-Poly1305 under a data key derived from
//! the folder key; 24-byte random nonces, so random nonces never repeat in
//! practice. Objects a device writes are also signed with its Ed25519 key,
//! over their path, so the storage cannot forge, swap or move them.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use syncmax_crypto::{DeviceKey, FolderKey, verify};
use syncmax_types::{ChunkId, DeviceId};

/// BLAKE3 derive-key context for the data key. Fixed for format v1.
const DATA_KEY_CONTEXT: &str = "syncmax 2026-12-16 cloud data key v1";
const NONCE: usize = 24;
const TAG: usize = 16;
const SIG: usize = 64;

/// Bytes a sealed blob adds to its plaintext.
pub const SEAL_OVERHEAD: usize = NONCE + TAG;

/// Data from the store failed a check: corrupt, forged or truncated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("bad object from the store: {0}")]
pub struct Bad(pub String);

pub fn bad(what: impl Into<String>) -> Bad {
    Bad(what.into())
}

#[derive(Clone)]
pub struct DataKey([u8; 32]);

impl std::fmt::Debug for DataKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DataKey(..)")
    }
}

fn chunk_aad(id: &ChunkId) -> Vec<u8> {
    [b"syncmax chunk v1\0".as_slice(), id.as_bytes()].concat()
}

fn object_aad(name: &str) -> Vec<u8> {
    [b"syncmax object v1\0".as_slice(), name.as_bytes()].concat()
}

impl DataKey {
    pub fn from_folder(k: &FolderKey) -> Self {
        Self(blake3::derive_key(DATA_KEY_CONTEXT, &k.0))
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new_from_slice(&self.0).expect("32-byte key")
    }

    /// nonce || ciphertext and tag.
    pub fn seal(&self, rng: &mut impl RngCore, aad: &[u8], msg: &[u8]) -> Vec<u8> {
        let mut nonce = [0u8; NONCE];
        rng.fill_bytes(&mut nonce);
        let ct = self
            .cipher()
            .encrypt(&XNonce::from(nonce), Payload { msg, aad })
            .expect("encryption of an in-memory buffer");
        [nonce.as_slice(), &ct].concat()
    }

    pub fn open(&self, aad: &[u8], blob: &[u8]) -> Result<Vec<u8>, Bad> {
        if blob.len() < SEAL_OVERHEAD {
            return Err(bad("sealed blob too short"));
        }
        let (nonce, ct) = blob.split_at(NONCE);
        let nonce = XNonce::try_from(nonce).expect("24-byte nonce");
        self.cipher()
            .decrypt(&nonce, Payload { msg: ct, aad })
            .map_err(|_| bad("decryption failed"))
    }

    pub fn seal_chunk(&self, rng: &mut impl RngCore, id: &ChunkId, data: &[u8]) -> Vec<u8> {
        self.seal(rng, &chunk_aad(id), data)
    }

    pub fn open_chunk(&self, id: &ChunkId, blob: &[u8]) -> Result<Vec<u8>, Bad> {
        self.open(&chunk_aad(id), blob)
    }

    /// An object stored at `name`, sealed and then signed by `dev`.
    pub fn seal_signed(
        &self,
        rng: &mut impl RngCore,
        dev: &DeviceKey,
        name: &str,
        msg: &[u8],
    ) -> Vec<u8> {
        let aad = object_aad(name);
        let blob = self.seal(rng, &aad, msg);
        let sig = dev.sign(&[aad.as_slice(), &blob].concat());
        [blob.as_slice(), &sig].concat()
    }

    /// Check `signer`'s signature over the object at `name`, then decrypt.
    pub fn open_signed(&self, signer: &DeviceId, name: &str, data: &[u8]) -> Result<Vec<u8>, Bad> {
        if data.len() < SEAL_OVERHEAD + SIG {
            return Err(bad(format!("{name}: too short")));
        }
        let (blob, sig) = data.split_at(data.len() - SIG);
        let aad = object_aad(name);
        let sig: [u8; SIG] = sig.try_into().expect("64 bytes");
        if !verify(signer, &[aad.as_slice(), blob].concat(), &sig) {
            return Err(bad(format!("{name}: bad signature")));
        }
        self.open(&aad, blob)
            .map_err(|e| bad(format!("{name}: {}", e.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn key() -> DataKey {
        DataKey::from_folder(&FolderKey([9; 32]))
    }

    #[test]
    fn chunks_open_only_with_their_id_and_key() {
        let mut rng = StdRng::seed_from_u64(1);
        let id = ChunkId([5; 32]);
        let blob = key().seal_chunk(&mut rng, &id, b"secret data");
        assert_eq!(blob.len(), 11 + SEAL_OVERHEAD);
        assert_eq!(key().open_chunk(&id, &blob).unwrap(), b"secret data");
        assert!(key().open_chunk(&ChunkId([6; 32]), &blob).is_err());
        let other = DataKey::from_folder(&FolderKey([8; 32]));
        assert!(other.open_chunk(&id, &blob).is_err());
        let mut flipped = blob.clone();
        flipped[30] ^= 1;
        assert!(key().open_chunk(&id, &flipped).is_err());
        assert!(key().open_chunk(&id, &blob[..10]).is_err());
    }

    #[test]
    fn signed_objects_check_signer_name_and_bytes() {
        let mut rng = StdRng::seed_from_u64(2);
        let dev = DeviceKey::from_bytes(&[3; 32]);
        let other = DeviceKey::from_bytes(&[4; 32]);
        let obj = key().seal_signed(&mut rng, &dev, "logs/a/1.seg", b"entries");
        assert_eq!(
            key().open_signed(&dev.id(), "logs/a/1.seg", &obj).unwrap(),
            b"entries"
        );
        assert!(
            key()
                .open_signed(&other.id(), "logs/a/1.seg", &obj)
                .is_err()
        );
        assert!(key().open_signed(&dev.id(), "logs/a/2.seg", &obj).is_err());
        let mut bad = obj.clone();
        bad[40] ^= 1;
        assert!(key().open_signed(&dev.id(), "logs/a/1.seg", &bad).is_err());
        // Re-signed by another device: the signature is valid, but not
        // from the device whose object this is.
        let forged = key().seal_signed(&mut rng, &other, "logs/a/1.seg", b"x");
        assert!(
            key()
                .open_signed(&dev.id(), "logs/a/1.seg", &forged)
                .is_err()
        );
    }

    #[test]
    fn the_data_key_is_derived_not_the_folder_key() {
        assert_ne!(key().0, [9; 32]);
        assert_ne!(key().0, FolderKey([9; 32]).chunk_key().0);
    }
}
