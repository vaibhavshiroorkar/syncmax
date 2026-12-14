use syncmax_types::{DeviceId, Mtime};

use crate::keys::{DeviceKey, verify};
use crate::{Error, Reader, Result, put_bytes};

/// Domain tag so a record signature can never pass as another message's.
const TAG: &[u8] = b"syncmax device record v1";

/// "Device `device`, named `name`, was added by `added_by` at `added_at`."
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRecord {
    pub device: DeviceId,
    pub name: String,
    pub added_by: DeviceId,
    pub added_at: Mtime,
}

impl DeviceRecord {
    fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(80 + self.name.len());
        out.extend_from_slice(self.device.as_bytes());
        put_bytes(&mut out, self.name.as_bytes());
        out.extend_from_slice(self.added_by.as_bytes());
        out.extend_from_slice(&self.added_at.to_le_bytes());
        out
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let device = DeviceId(r.array()?);
        let name =
            String::from_utf8(r.bytes()?.to_vec()).map_err(|_| Error::Malformed("device name"))?;
        Ok(Self {
            device,
            name,
            added_by: DeviceId(r.array()?),
            added_at: r.i64()?,
        })
    }

    fn signed_message(&self) -> Vec<u8> {
        [TAG, &self.to_bytes()].concat()
    }

    /// Sign as `key`, which must be the record's `added_by` device.
    pub fn sign(self, key: &DeviceKey) -> SignedRecord {
        assert_eq!(key.id(), self.added_by, "a record is signed by its adder");
        let sig = key.sign(&self.signed_message());
        SignedRecord { record: self, sig }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedRecord {
    pub record: DeviceRecord,
    pub sig: [u8; 64],
}

impl SignedRecord {
    /// True if `added_by` really signed this record.
    pub fn verify(&self) -> bool {
        verify(
            &self.record.added_by,
            &self.record.signed_message(),
            &self.sig,
        )
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.record.to_bytes();
        out.extend_from_slice(&self.sig);
        out
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self> {
        let record = DeviceRecord::read(r)?;
        Ok(Self {
            record,
            sig: r.array()?,
        })
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b, "device record");
        let s = Self::read(&mut r)?;
        r.end()?;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(by: &DeviceKey, device: DeviceId) -> DeviceRecord {
        DeviceRecord {
            device,
            name: "laptop".into(),
            added_by: by.id(),
            added_at: 1_797_244_325_000_000_000,
        }
    }

    #[test]
    fn records_round_trip_and_verify() {
        let a = DeviceKey::generate();
        let b = DeviceKey::generate();
        let s = record(&a, b.id()).sign(&a);
        assert!(s.verify());
        let back = SignedRecord::from_bytes(&s.to_bytes()).unwrap();
        assert_eq!(back, s);
        assert!(back.verify());
    }

    #[test]
    fn tampered_records_fail() {
        let a = DeviceKey::generate();
        let b = DeviceKey::generate();
        let mut s = record(&a, b.id()).sign(&a);
        s.record.name = "evil".into();
        assert!(!s.verify());
        let mut s = record(&a, b.id()).sign(&a);
        s.record.added_by = b.id();
        assert!(!s.verify(), "claiming another adder breaks the signature");
        let bytes = record(&a, b.id()).sign(&a).to_bytes();
        assert!(SignedRecord::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    }
}
