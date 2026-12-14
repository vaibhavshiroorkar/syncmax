//! Pairing: a new device joins with a one-time code (ARCHITECTURE,
//! "Identity, pairing and the space").
//!
//! The new device (the listener) shows a code: its device id, its address
//! and a one-time secret. An existing device (the dialer) connects to that
//! id over iroh, so QUIC already authenticates both keys. Then:
//!
//! 1. Both send a SPAKE2 message keyed by the secret, with both device ids
//!    as the SPAKE2 identities. A man in the middle would see different ids
//!    on each side and could not complete without the secret.
//! 2. Both send a confirmation MAC over the shared key and check the other's.
//! 3. They swap names, and the device that gives a folder sends a
//!    [`Grant`]: the folder id and key and signed records for both devices.
//!    The code says which side gives (`syncmax-net`, `pair/2`).
//!
//! One wrong guess ends the attempt: the listener makes a new secret for
//! the next try, so the code cannot be brute-forced online.

use rand::RngCore;
use spake2::{Ed25519Group, Identity, Password, Spake2};
use syncmax_types::{DeviceId, FolderId};

use crate::keys::FolderKey;
use crate::record::SignedRecord;
use crate::{Error, Reader, Result, put_bytes};

/// Crockford base32: no I, L, O or U, so a code read aloud is unambiguous.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The one-time pairing secret: 80 random bits, shown as 16 characters.
#[derive(Clone, PartialEq, Eq)]
pub struct PairSecret([u8; 10]);

impl PairSecret {
    pub fn generate() -> Self {
        let mut s = [0; 10];
        rand::rng().fill_bytes(&mut s);
        Self(s)
    }

    /// `XXXX-XXXX-XXXX-XXXX` in Crockford base32.
    pub fn to_text(&self) -> String {
        let mut bits = 0u128;
        for b in self.0 {
            bits = (bits << 8) | u128::from(b);
        }
        let chars: Vec<char> = (0..16)
            .map(|i| ALPHABET[((bits >> (75 - 5 * i)) & 31) as usize] as char)
            .collect();
        chars
            .chunks(4)
            .map(|c| c.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("-")
    }

    /// Parse a code typed by a person: dashes and spaces ignored, any case,
    /// and the look-alikes O, I and L read as 0, 1 and 1.
    pub fn parse(text: &str) -> Result<Self> {
        let mut bits = 0u128;
        let mut n = 0;
        for c in text.chars().filter(|c| !matches!(c, '-' | ' ')) {
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            let v = ALPHABET
                .iter()
                .position(|&a| a as char == c)
                .ok_or(Error::Malformed("pairing code"))?;
            bits = (bits << 5) | v as u128;
            n += 1;
        }
        if n != 16 {
            return Err(Error::Malformed("pairing code"));
        }
        let mut s = [0; 10];
        for (i, b) in s.iter_mut().enumerate() {
            *b = (bits >> (72 - 8 * i)) as u8;
        }
        Ok(Self(s))
    }
}

impl std::fmt::Debug for PairSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairSecret(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The existing device: it dials and grants.
    Dialer,
    /// The new device: it shows the code and listens.
    Listener,
}

/// Step 1: the SPAKE2 exchange.
pub struct Pairing {
    role: Role,
    spake: Spake2<Ed25519Group>,
}

impl Pairing {
    /// Start; returns the message to send to the other side.
    pub fn start(
        secret: &PairSecret,
        role: Role,
        dialer: &DeviceId,
        listener: &DeviceId,
    ) -> (Self, Vec<u8>) {
        let pw = Password::new(secret.0);
        let (a, b) = (
            Identity::new(dialer.as_bytes()),
            Identity::new(listener.as_bytes()),
        );
        let (spake, msg) = match role {
            Role::Dialer => Spake2::<Ed25519Group>::start_a(&pw, &a, &b),
            Role::Listener => Spake2::<Ed25519Group>::start_b(&pw, &a, &b),
        };
        (Self { role, spake }, msg)
    }

    /// The other side's message arrived. The session key exists now, but
    /// whether both sides hold the same one is only known after the
    /// confirmations.
    pub fn finish(self, theirs: &[u8]) -> Result<Session> {
        let key = self
            .spake
            .finish(theirs)
            .map_err(|_| Error::Pairing("bad SPAKE2 message"))?;
        let key: [u8; 32] = blake3::derive_key("syncmax 2026-12-14 pair session v1", &key);
        Ok(Session {
            role: self.role,
            key,
        })
    }
}

/// Step 2: key confirmation.
pub struct Session {
    role: Role,
    key: [u8; 32],
}

impl Session {
    fn mac(&self, role: Role) -> blake3::Hash {
        let tag: &[u8] = match role {
            Role::Dialer => b"confirm dialer",
            Role::Listener => b"confirm listener",
        };
        blake3::keyed_hash(&self.key, tag)
    }

    /// The confirmation to send.
    pub fn confirmation(&self) -> [u8; 32] {
        *self.mac(self.role).as_bytes()
    }

    /// Check the other side's confirmation (constant-time compare). A
    /// mismatch means a wrong code or a man in the middle.
    pub fn check(&self, theirs: &[u8]) -> Result<()> {
        let other = match self.role {
            Role::Dialer => Role::Listener,
            Role::Listener => Role::Dialer,
        };
        let theirs: [u8; 32] = theirs
            .try_into()
            .map_err(|_| Error::Pairing("confirmation has the wrong length"))?;
        if self.mac(other) == blake3::Hash::from(theirs) {
            Ok(())
        } else {
            Err(Error::Pairing("wrong code, or someone in the middle"))
        }
    }
}

/// Step 3: what the giving device hands the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub folder: FolderId,
    pub folder_key: FolderKey,
    pub folder_name: String,
    /// The receiver's record and the giver's own, both signed by the giver.
    pub records: Vec<SignedRecord>,
}

impl Grant {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(self.folder.as_bytes());
        out.extend_from_slice(&self.folder_key.0);
        put_bytes(&mut out, self.folder_name.as_bytes());
        let n = u16::try_from(self.records.len()).expect("under 64 Ki records");
        out.extend_from_slice(&n.to_le_bytes());
        for r in &self.records {
            put_bytes(&mut out, &r.to_bytes());
        }
        out
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b, "grant");
        let folder = FolderId(r.array()?);
        let folder_key = FolderKey(r.array()?);
        let folder_name =
            String::from_utf8(r.bytes()?.to_vec()).map_err(|_| Error::Malformed("folder name"))?;
        let n = r.u16()?;
        let records = (0..n)
            .map(|_| SignedRecord::from_bytes(r.bytes()?))
            .collect::<Result<Vec<_>>>()?;
        r.end()?;
        Ok(Self {
            folder,
            folder_key,
            folder_name,
            records,
        })
    }

    /// The receiver's check: every record is signed by the giver it is
    /// talking to, and one of them adds the receiver itself.
    pub fn check(&self, me: &DeviceId, giver: &DeviceId) -> Result<()> {
        if !self
            .records
            .iter()
            .all(|r| r.verify() && r.record.added_by == *giver)
        {
            return Err(Error::BadSignature);
        }
        if !self.records.iter().any(|r| r.record.device == *me) {
            return Err(Error::Pairing("grant has no record for this device"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceKey, DeviceRecord};

    fn run(dialer_secret: &PairSecret, listener_secret: &PairSecret) -> (Result<()>, Result<()>) {
        let (d, l) = (DeviceKey::generate().id(), DeviceKey::generate().id());
        let (pd, md) = Pairing::start(dialer_secret, Role::Dialer, &d, &l);
        let (pl, ml) = Pairing::start(listener_secret, Role::Listener, &d, &l);
        let sd = pd.finish(&ml).unwrap();
        let sl = pl.finish(&md).unwrap();
        (sd.check(&sl.confirmation()), sl.check(&sd.confirmation()))
    }

    #[test]
    fn same_code_confirms_on_both_sides() {
        let s = PairSecret::generate();
        let (d, l) = run(&s, &s);
        d.unwrap();
        l.unwrap();
    }

    #[test]
    fn wrong_code_fails_on_both_sides() {
        let (d, l) = run(&PairSecret::generate(), &PairSecret::generate());
        assert!(d.is_err() && l.is_err());
    }

    #[test]
    fn different_ids_fail_like_a_man_in_the_middle() {
        let s = PairSecret::generate();
        let (d, l, m) = (
            DeviceKey::generate().id(),
            DeviceKey::generate().id(),
            DeviceKey::generate().id(),
        );
        // The dialer thinks it talks to l; the listener sees m as the dialer.
        let (pd, md) = Pairing::start(&s, Role::Dialer, &d, &l);
        let (pl, ml) = Pairing::start(&s, Role::Listener, &m, &l);
        let sd = pd.finish(&ml).unwrap();
        let sl = pl.finish(&md).unwrap();
        assert!(sd.check(&sl.confirmation()).is_err());
        assert!(sl.check(&sd.confirmation()).is_err());
    }

    #[test]
    fn code_text_round_trips_and_forgives_look_alikes() {
        let s = PairSecret::generate();
        let t = s.to_text();
        assert_eq!(t.len(), 19);
        assert_eq!(PairSecret::parse(&t).unwrap(), s);
        assert_eq!(PairSecret::parse(&t.to_lowercase()).unwrap(), s);
        let s0 = PairSecret([0; 10]);
        assert_eq!(s0.to_text(), "0000-0000-0000-0000");
        assert_eq!(PairSecret::parse("oooo oooo OOOO-0000").unwrap(), s0);
        assert!(PairSecret::parse("0000-0000-0000-000").is_err());
        assert!(PairSecret::parse("0000-0000-0000-000U").is_err());
    }

    #[test]
    fn grant_round_trips_and_checks_its_signer() {
        let dialer = DeviceKey::generate();
        let me = DeviceKey::generate().id();
        let rec = |device, name: &str| {
            DeviceRecord {
                device,
                name: name.into(),
                added_by: dialer.id(),
                added_at: 1,
            }
            .sign(&dialer)
        };
        let g = Grant {
            folder: FolderId([7; 16]),
            folder_key: FolderKey([9; 32]),
            folder_name: "Documents".into(),
            records: vec![rec(me, "new"), rec(dialer.id(), "old")],
        };
        let back = Grant::from_bytes(&g.to_bytes()).unwrap();
        assert_eq!(back, g);
        back.check(&me, &dialer.id()).unwrap();
        let stranger = DeviceKey::generate().id();
        assert!(
            back.check(&me, &stranger).is_err(),
            "signed by someone else"
        );
        assert!(back.check(&stranger, &dialer.id()).is_err(), "not for me");
    }
}
