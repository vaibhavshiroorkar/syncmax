//! Pairing from the app. The PC shows a code (as a QR) and waits; the
//! phone scans it and joins. The running daemon hands the pairing link
//! over through its inbox, so syncing goes on while the code is shown.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use syncmax_daemon::pairing::{self, Offer, Outcome};
use syncmax_daemon::{Node, PairCode};
use tokio::sync::mpsc;

use crate::{App, Error, Result};

pub(crate) struct Pending {
    code: PairCode,
    offer: Offer,
    links: mpsc::UnboundedReceiver<syncmax_daemon::net::Link>,
}

/// This machine's address on its LAN: the source address it would use to
/// reach a documentation-only address (RFC 5737). Connecting a UDP socket
/// sends nothing; it only asks the OS for a route.
pub fn lan_ip() -> Result<IpAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
    let ip = s.local_addr()?.ip();
    if ip.is_unspecified() || ip.is_loopback() {
        return Err(Error::State("not connected to a network".into()));
    }
    Ok(ip)
}

impl App {
    /// Make a pairing code and start listening for it. The daemon starts if
    /// it is not running. `ip` overrides the address put in the code (tests
    /// use loopback); by default it is this machine's LAN address. Then call
    /// [`App::pair_wait`].
    pub fn pair_show(&self, offer: Offer, ip: Option<IpAddr>) -> Result<String> {
        if !self.device()?.listens {
            return Err(Error::State(
                "this device does not listen; show the code on the other device".into(),
            ));
        }
        offer.check(&self.home.load()?)?;
        self.start()?;
        let port = self
            .listen_addrs()
            .first()
            .map(|a| a.port())
            .ok_or_else(|| Error::State("the daemon has no address".into()))?;
        let ip = match ip {
            Some(ip) => ip,
            None => lan_ip()?,
        };
        let me = self.home.key()?.id();
        let code = pairing::new_code(me, SocketAddr::new(ip, port), &offer);
        let text = code.to_string();
        let (tx, links) = mpsc::unbounded_channel();
        *self.pair_inbox.lock().expect("inbox lock") = Some(tx);
        *self.pending.lock().expect("pending lock") = Some(Pending { code, offer, links });
        Ok(text)
    }

    /// Wait up to `timeout` for the other device, pair, save, and restart
    /// the daemon so it syncs with the new peer. A code works once: a wrong
    /// secret ends it.
    pub fn pair_wait(&self, timeout: Duration) -> Result<Outcome> {
        let mut p = self
            .pending
            .lock()
            .expect("pending lock")
            .take()
            .ok_or_else(|| Error::State("no pairing code is shown".into()))?;
        let got = self
            .rt
            .block_on(async { tokio::time::timeout(timeout, p.links.recv()).await });
        self.pair_cancel();
        let mut link = match got {
            Ok(Some(link)) => link,
            Ok(None) => return Err(Error::State("pairing cancelled".into())),
            Err(_) => return Err(Error::State("no device used the code in time".into())),
        };
        let config = self.config.lock().expect("config lock");
        let out = self.rt.block_on(pairing::answer(
            &self.home,
            &mut link,
            &p.code.secret,
            &p.offer,
            self.opener.clone(),
        ));
        // The link holds the daemon's endpoint open; drop it so the
        // restart can bind the same port.
        drop(link);
        self.restarting(|| Ok(()))?;
        drop(config);
        Ok(out?)
    }

    /// Stop listening for a shown code. A waiting [`App::pair_wait`] ends.
    pub fn pair_cancel(&self) {
        *self.pair_inbox.lock().expect("inbox lock") = None;
    }

    /// Pair with a code another device shows. A device that does not
    /// listen (a phone) tells the other side not to dial it.
    pub fn pair_join(&self, code: &str, offer: Offer) -> Result<Outcome> {
        let code: PairCode = code
            .parse()
            .map_err(|e: syncmax_daemon::net::Error| Error::State(e.to_string()))?;
        let config = self.config.lock().expect("config lock");
        let cfg = self.home.load()?;
        let key = self.home.key()?;
        let my_addr = match cfg.listen.port() {
            0 => None,
            port => Some(SocketAddr::new(lan_ip()?, port)),
        };
        let out = self.rt.block_on(async {
            let node = Node::bind(&key, (Ipv4Addr::UNSPECIFIED, 0).into())
                .await
                .map_err(syncmax_daemon::Error::from)?;
            let r = pairing::dial(
                &self.home,
                &node,
                my_addr,
                &code,
                &offer,
                self.opener.clone(),
            )
            .await;
            node.close().await;
            r
        });
        self.restarting(|| Ok(()))?;
        drop(config);
        Ok(out?)
    }
}
