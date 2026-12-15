//! Where objects live (ARCHITECTURE, "Cloud peer format"):
//!
//! ```text
//! syncmax/v1/folders/<folder-id>/
//!   logs/<device-id>/<n>.seg     log segment n, n as 16 hex digits
//!   logs/<device-id>/<n>.snap    snapshot covering segments 1 to n
//!   packs/<xx>/<pack-id>.pack    xx: the id's first two hex digits
//!   gc/<device-id>.cond          that device's GC condemnations
//!   leases/<device-id>.lease     that device's advisory GC lease
//! ```
//!
//! Every name a device writes contains its own id, so two devices never
//! write the same object.

use syncmax_types::{DeviceId, FolderId};

pub type PackId = [u8; 16];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Seg,
    Snap,
}

#[derive(Debug, Clone)]
pub struct Layout {
    root: String,
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

impl Layout {
    pub fn new(folder: &FolderId) -> Self {
        Self {
            root: format!("syncmax/v1/folders/{folder}/"),
        }
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn logs(&self) -> String {
        format!("{}logs/", self.root)
    }

    pub fn log(&self, dev: &DeviceId, n: u64, kind: LogKind) -> String {
        let ext = match kind {
            LogKind::Seg => "seg",
            LogKind::Snap => "snap",
        };
        format!("{}logs/{dev}/{n:016x}.{ext}", self.root)
    }

    pub fn parse_log(&self, path: &str) -> Option<(DeviceId, u64, LogKind)> {
        let rest = path.strip_prefix(&self.root)?.strip_prefix("logs/")?;
        let (dev, file) = rest.split_once('/')?;
        let (n, ext) = file.split_once('.')?;
        let kind = match ext {
            "seg" => LogKind::Seg,
            "snap" => LogKind::Snap,
            _ => return None,
        };
        if n.len() != 16 {
            return None;
        }
        let n = u64::from_str_radix(n, 16).ok()?;
        Some((DeviceId(unhex(dev)?), n, kind))
    }

    pub fn packs(&self) -> String {
        format!("{}packs/", self.root)
    }

    pub fn pack(&self, id: &PackId) -> String {
        let h = hex(id);
        format!("{}packs/{}/{h}.pack", self.root, &h[..2])
    }

    pub fn parse_pack(&self, path: &str) -> Option<PackId> {
        let rest = path.strip_prefix(&self.root)?.strip_prefix("packs/")?;
        let (dir, file) = rest.split_once('/')?;
        let id = unhex(file.strip_suffix(".pack")?)?;
        (hex(&id)[..2] == *dir).then_some(id)
    }

    pub fn conds(&self) -> String {
        format!("{}gc/", self.root)
    }

    pub fn cond(&self, dev: &DeviceId) -> String {
        format!("{}gc/{dev}.cond", self.root)
    }

    pub fn parse_cond(&self, path: &str) -> Option<DeviceId> {
        let rest = path.strip_prefix(&self.root)?.strip_prefix("gc/")?;
        Some(DeviceId(unhex(rest.strip_suffix(".cond")?)?))
    }

    pub fn leases(&self) -> String {
        format!("{}leases/", self.root)
    }

    pub fn lease(&self, dev: &DeviceId) -> String {
        format!("{}leases/{dev}.lease", self.root)
    }

    pub fn parse_lease(&self, path: &str) -> Option<DeviceId> {
        let rest = path.strip_prefix(&self.root)?.strip_prefix("leases/")?;
        Some(DeviceId(unhex(rest.strip_suffix(".lease")?)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_round_trip_and_reject_strangers() {
        let l = Layout::new(&FolderId([1; 16]));
        let d = DeviceId([0xab; 32]);
        let p = l.log(&d, 0x2a, LogKind::Seg);
        assert!(p.ends_with("/logs/abababababababababababababababababababababababababababababababab/000000000000002a.seg"));
        assert_eq!(l.parse_log(&p), Some((d, 42, LogKind::Seg)));
        assert_eq!(
            l.parse_log(&l.log(&d, 7, LogKind::Snap)),
            Some((d, 7, LogKind::Snap))
        );
        let id = [0x3c; 16];
        assert_eq!(l.parse_pack(&l.pack(&id)), Some(id));
        assert_eq!(l.parse_cond(&l.cond(&d)), Some(d));
        assert_eq!(l.parse_lease(&l.lease(&d)), Some(d));
        assert_eq!(l.parse_log(&format!("{}logs/xyz/1.seg", l.root())), None);
        assert_eq!(
            l.parse_pack(&format!("{}packs/00/{}.pack", l.root(), hex(&id))),
            None
        );
        assert_eq!(l.parse_log("other/logs/a/b.seg"), None);
    }
}
