//! Keys and the pairing handshake.
//!
//! - A device key is an Ed25519 key pair; its public half is the
//!   [`DeviceId`] and also the device's iroh address.
//! - A folder key is 32 random bytes; the chunk-id key derives from it.
//! - A [`SignedRecord`] says "device X, named N, was added by device Y".
//! - [`pair`] is the SPAKE2 handshake that lets a new device join with a
//!   one-time code, sans-IO like the engine: bytes in, bytes out.
//!
//! M2 keeps the device key in a file; the OS key store comes later
//! (plan, non-goals). Folder-key wrapping with HPKE comes with the cloud
//! peer in M3.

mod keys;
pub mod pair;
mod record;

pub use keys::{DeviceKey, FolderKey, verify};
pub use record::{DeviceRecord, SignedRecord};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("bad key file {0}: {1}")]
    KeyFile(String, String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("malformed {0}")]
    Malformed(&'static str),
    #[error("signature does not verify")]
    BadSignature,
    #[error("pairing failed: {0}")]
    Pairing(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Reads length-prefixed fields from a byte slice; every read checks bounds.
pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    what: &'static str,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8], what: &'static str) -> Self {
        Self { buf, what }
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.buf.len() < n {
            return Err(Error::Malformed(self.what));
        }
        let (head, rest) = self.buf.split_at(n);
        self.buf = rest;
        Ok(head)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("length checked"))
    }

    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    /// A u16-length-prefixed byte string.
    pub fn bytes(&mut self) -> Result<&'a [u8]> {
        let n = self.u16()? as usize;
        self.take(n)
    }

    pub fn end(self) -> Result<()> {
        if self.buf.is_empty() {
            Ok(())
        } else {
            Err(Error::Malformed(self.what))
        }
    }
}

/// Append a u16-length-prefixed byte string.
pub(crate) fn put_bytes(out: &mut Vec<u8>, b: &[u8]) {
    let n = u16::try_from(b.len()).expect("field under 64 KiB");
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(b);
}
