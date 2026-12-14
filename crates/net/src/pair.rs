//! Pairing over a link: runs the handshake in `syncmax_crypto::pair`.

use std::net::SocketAddr;
use std::str::FromStr;

use syncmax_crypto::pair::{Grant, PairSecret, Pairing, Role};
use syncmax_types::DeviceId;

use crate::{Error, Link, Node, PAIR_ALPN, Result};

/// Frames before the confirmations pass come from a peer not yet trusted.
const SMALL: usize = 4096;
/// What the listener sends at the end when the grant checks out.
const ACK: &[u8] = b"ok";

/// What the new device shows: who to dial, where, and the one-time secret.
/// As text: `syncmax:<device id>@<address>/<secret>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairCode {
    pub device: DeviceId,
    pub addr: SocketAddr,
    pub secret: PairSecret,
}

impl std::fmt::Display for PairCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "syncmax:{}@{}/{}",
            self.device,
            self.addr,
            self.secret.to_text()
        )
    }
}

impl FromStr for PairCode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let bad = || Error::Protocol(format!("not a pairing code: {s}"));
        let rest = s.trim().strip_prefix("syncmax:").ok_or_else(bad)?;
        let (device, rest) = rest.split_once('@').ok_or_else(bad)?;
        let (addr, secret) = rest.rsplit_once('/').ok_or_else(bad)?;
        Ok(Self {
            device: device.parse().map_err(|_| bad())?,
            addr: addr.parse().map_err(|_| bad())?,
            secret: PairSecret::parse(secret)?,
        })
    }
}

/// SPAKE2 and key confirmation on an open link; both roles.
async fn handshake(
    link: &mut Link,
    secret: &PairSecret,
    role: Role,
    dialer: DeviceId,
    listener: DeviceId,
) -> Result<()> {
    let (pairing, msg) = Pairing::start(secret, role, &dialer, &listener);
    link.send(&msg).await?;
    let theirs = recv_small(link).await?;
    let session = pairing.finish(&theirs)?;
    link.send(&session.confirmation()).await?;
    let confirm = recv_small(link).await?;
    session.check(&confirm)?;
    Ok(())
}

async fn recv_small(link: &mut Link) -> Result<Vec<u8>> {
    link.reader
        .recv_max(SMALL)
        .await?
        .ok_or_else(|| Error::Protocol("peer left during pairing".into()))
}

/// The existing device's side: dial the code's device, confirm the code,
/// and hand over the grant that `make_grant` builds from the new device's
/// name, then the address this device listens on, if it has one the new
/// device can dial. Returns the new device's name.
pub async fn dial(
    node: &Node,
    code: &PairCode,
    my_addr: Option<SocketAddr>,
    make_grant: impl FnOnce(&str) -> Grant,
) -> Result<String> {
    let mut link = node.dial(code.device, code.addr, PAIR_ALPN, &[]).await?;
    handshake(
        &mut link,
        &code.secret,
        Role::Dialer,
        node.id(),
        code.device,
    )
    .await?;
    let name = String::from_utf8(recv_small(&mut link).await?)
        .map_err(|_| Error::Protocol("device name is not UTF-8".into()))?;
    link.send(&make_grant(&name).to_bytes()).await?;
    let addr = my_addr.map(|a| a.to_string()).unwrap_or_default();
    link.send(addr.as_bytes()).await?;
    if recv_small(&mut link).await? != ACK {
        return Err(Error::Protocol("new device rejected the grant".into()));
    }
    link.closer().close("paired");
    Ok(name)
}

/// What the new device learns from pairing.
#[derive(Debug)]
pub struct Paired {
    pub grant: Grant,
    pub dialer: DeviceId,
    /// Where the dialer listens, if it said.
    pub dialer_addr: Option<SocketAddr>,
}

/// The new device's side, on a link that arrived with `PAIR_ALPN`: confirm
/// the code, send this device's name, and check the grant.
pub async fn listen(
    link: &mut Link,
    me: DeviceId,
    secret: &PairSecret,
    name: &str,
) -> Result<Paired> {
    if link.alpn != PAIR_ALPN {
        return Err(Error::Protocol("not a pairing connection".into()));
    }
    let dialer = link.remote;
    handshake(link, secret, Role::Listener, dialer, me).await?;
    link.send(name.as_bytes()).await?;
    let grant = link
        .recv()
        .await?
        .ok_or_else(|| Error::Protocol("peer left before the grant".into()))?;
    let grant = Grant::from_bytes(&grant)?;
    grant.check(&me, &dialer)?;
    let addr = recv_small(link).await?;
    let dialer_addr = match addr.as_slice() {
        [] => None,
        a => Some(
            std::str::from_utf8(a)
                .ok()
                .and_then(|a| a.parse().ok())
                .ok_or_else(|| Error::Protocol("bad dialer address".into()))?,
        ),
    };
    link.send(ACK).await?;
    // Wait for the dialer to close, so the ack is delivered before we drop.
    link.closer().closed().await;
    Ok(Paired {
        grant,
        dialer,
        dialer_addr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_text_round_trips() {
        let c = PairCode {
            device: DeviceId([0xab; 32]),
            addr: "127.0.0.1:4242".parse().unwrap(),
            secret: PairSecret::generate(),
        };
        let t = c.to_string();
        assert!(t.starts_with("syncmax:abab"));
        assert_eq!(t.parse::<PairCode>().unwrap(), c);
        let v6 = PairCode {
            addr: "[::1]:9".parse().unwrap(),
            ..c.clone()
        };
        assert_eq!(v6.to_string().parse::<PairCode>().unwrap(), v6);
        assert!("syncmax:zz@1.2.3.4:5/0000".parse::<PairCode>().is_err());
    }
}
