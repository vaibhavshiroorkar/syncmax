//! Pairing over a link: runs the handshake in `syncmax_crypto::pair`.
//!
//! The device that shows the code listens; the other dials. The code says
//! whether the listener gives a folder or takes one, so a PC can show a
//! code either to share its folder with a phone or to receive the phone's.
//!
//! After SPAKE2 and key confirmation (`pair/2`):
//!
//! 1. Listener: its mode byte (`G` gives, `T` takes), then its name.
//! 2. Dialer: its name.
//! 3. The giver: the grant, made out to the other's name.
//! 4. Dialer: the address it listens on, or nothing if it is not to be
//!    dialed (a phone).
//! 5. Listener: `ok`. The dialer closes.

use std::net::SocketAddr;
use std::str::FromStr;

use syncmax_crypto::pair::{Grant, PairSecret, Pairing, Role};
use syncmax_types::DeviceId;

use crate::{Error, Link, Node, PAIR_ALPN, Result};

/// Frames before the confirmations pass come from a peer not yet trusted.
const SMALL: usize = 4096;
/// What the listener sends at the end when the grant checks out.
const ACK: &[u8] = b"ok";
const GIVE_SUFFIX: &str = "/give";

/// What the device showing the code does with a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// It shares one of its folders with the device that scans the code.
    Gives,
    /// It receives a folder from the device that scans the code (M2).
    Takes,
}

impl Mode {
    fn byte(self) -> u8 {
        match self {
            Mode::Gives => b'G',
            Mode::Takes => b'T',
        }
    }
}

/// What the listener shows: who to dial, where, the one-time secret, and
/// whether it gives or takes. As text:
/// `syncmax:<device id>@<address>/<secret>`, with `/give` at the end when
/// it gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairCode {
    pub device: DeviceId,
    pub addr: SocketAddr,
    pub secret: PairSecret,
    pub mode: Mode,
}

impl std::fmt::Display for PairCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "syncmax:{}@{}/{}{}",
            self.device,
            self.addr,
            self.secret.to_text(),
            if self.mode == Mode::Gives {
                GIVE_SUFFIX
            } else {
                ""
            }
        )
    }
}

impl FromStr for PairCode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let bad = || Error::Protocol(format!("not a pairing code: {s}"));
        let rest = s.trim().strip_prefix("syncmax:").ok_or_else(bad)?;
        let (rest, mode) = match rest.strip_suffix(GIVE_SUFFIX) {
            Some(r) => (r, Mode::Gives),
            None => (rest, Mode::Takes),
        };
        let (device, rest) = rest.split_once('@').ok_or_else(bad)?;
        let (addr, secret) = rest.rsplit_once('/').ok_or_else(bad)?;
        Ok(Self {
            device: device.parse().map_err(|_| bad())?,
            addr: addr.parse().map_err(|_| bad())?,
            secret: PairSecret::parse(secret)?,
            mode,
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

fn utf8(b: Vec<u8>, what: &str) -> Result<String> {
    String::from_utf8(b).map_err(|_| Error::Protocol(format!("{what} is not UTF-8")))
}

/// Receive a grant and check it is made out to `me` by `giver`.
async fn recv_grant(link: &mut Link, me: &DeviceId, giver: &DeviceId) -> Result<Grant> {
    let b = link
        .recv()
        .await?
        .ok_or_else(|| Error::Protocol("peer left before the grant".into()))?;
    let g = Grant::from_bytes(&b)?;
    g.check(me, giver)?;
    Ok(g)
}

/// Builds a grant from the other device's name.
pub type MakeGrant = Box<dyn FnOnce(&str) -> Grant + Send>;

/// What one side learns from pairing.
#[derive(Debug)]
pub struct Paired {
    pub peer: DeviceId,
    pub peer_name: String,
    /// Where the peer listens, if it said (only the dialer says).
    pub peer_addr: Option<SocketAddr>,
    /// The folder received, if this side took one.
    pub grant: Option<Grant>,
}

/// The dialer's side: dial the code's device, confirm the code, swap names,
/// and give or take a folder as the code says. `make_grant` is called with
/// the listener's name when the listener takes; it is not called when the
/// listener gives. `my_addr` is where this device can be dialed, if at all.
pub async fn dial(
    node: &Node,
    code: &PairCode,
    my_name: &str,
    my_addr: Option<SocketAddr>,
    make_grant: impl FnOnce(&str) -> Grant,
) -> Result<Paired> {
    let me = node.id();
    let mut link = node.dial(code.device, code.addr, PAIR_ALPN, &[]).await?;
    handshake(&mut link, &code.secret, Role::Dialer, me, code.device).await?;
    let hello = recv_small(&mut link).await?;
    let (&mode, name) = hello
        .split_first()
        .ok_or_else(|| Error::Protocol("empty hello".into()))?;
    if mode != code.mode.byte() {
        return Err(Error::Protocol(
            "the other device's mode does not match its code".into(),
        ));
    }
    let peer_name = utf8(name.to_vec(), "device name")?;
    link.send(my_name.as_bytes()).await?;
    let grant = match code.mode {
        Mode::Takes => {
            link.send(&make_grant(&peer_name).to_bytes()).await?;
            None
        }
        Mode::Gives => Some(recv_grant(&mut link, &me, &code.device).await?),
    };
    let addr = my_addr.map(|a| a.to_string()).unwrap_or_default();
    link.send(addr.as_bytes()).await?;
    if recv_small(&mut link).await? != ACK {
        return Err(Error::Protocol("the other device refused".into()));
    }
    link.closer().close("paired");
    Ok(Paired {
        peer: code.device,
        peer_name,
        peer_addr: Some(code.addr),
        grant,
    })
}

/// The listener's side, on a link that arrived with `PAIR_ALPN`. With
/// `give` it gives the folder `give` makes from the dialer's name; without
/// it, it takes one.
pub async fn listen(
    link: &mut Link,
    me: DeviceId,
    secret: &PairSecret,
    my_name: &str,
    give: Option<MakeGrant>,
) -> Result<Paired> {
    if link.alpn != PAIR_ALPN {
        return Err(Error::Protocol("not a pairing connection".into()));
    }
    let dialer = link.remote;
    handshake(link, secret, Role::Listener, dialer, me).await?;
    let mode = if give.is_some() {
        Mode::Gives
    } else {
        Mode::Takes
    };
    let mut hello = vec![mode.byte()];
    hello.extend_from_slice(my_name.as_bytes());
    link.send(&hello).await?;
    let peer_name = utf8(recv_small(link).await?, "device name")?;
    let grant = match give {
        Some(make) => {
            link.send(&make(&peer_name).to_bytes()).await?;
            None
        }
        None => Some(recv_grant(link, &me, &dialer).await?),
    };
    let addr = recv_small(link).await?;
    let peer_addr = match addr.as_slice() {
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
        peer: dialer,
        peer_name,
        peer_addr,
        grant,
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
            mode: Mode::Takes,
        };
        let t = c.to_string();
        assert!(t.starts_with("syncmax:abab"));
        assert_eq!(t.parse::<PairCode>().unwrap(), c);
        let give = PairCode {
            mode: Mode::Gives,
            ..c.clone()
        };
        assert!(give.to_string().ends_with("/give"));
        assert_eq!(give.to_string().parse::<PairCode>().unwrap(), give);
        let v6 = PairCode {
            addr: "[::1]:9".parse().unwrap(),
            ..give
        };
        assert_eq!(v6.to_string().parse::<PairCode>().unwrap(), v6);
        assert!("syncmax:zz@1.2.3.4:5/0000".parse::<PairCode>().is_err());
    }
}
