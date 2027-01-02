//! The iroh transport (ARCHITECTURE, `syncmax-net`).
//!
//! M2 runs iroh with no relays and no address lookup: a device dials a
//! peer's id at a static address it already knows (plan, non-goals). n0's
//! public relays stay off until the user approves them (PENDING, spike a).
//!
//! One QUIC connection per peer and protocol, one bidirectional stream on
//! it, and length-prefixed frames on the stream: a u32 little-endian length,
//! then that many bytes.

mod frames;
pub mod pair;

use std::net::SocketAddr;

use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, QuicTransportConfig, presets};
use iroh::{Endpoint, EndpointAddr, NetReportConfig, PublicKey, RelayMode};
use syncmax_crypto::DeviceKey;
use syncmax_types::DeviceId;

pub use frames::{FrameReader, FrameWriter, MAX_FRAME};

/// Opening frames are short: a folder id, or nothing.
const MAX_OPENING: usize = 256;
/// A peer that vanished without closing (killed, unplugged) counts as gone
/// after this long. iroh sends a heartbeat every 5 s, so a live idle link
/// never reaches it; iroh's own default is 30 s.
const IDLE: Duration = Duration::from_secs(10);

/// How long a taken port is tried again. A closed node's socket goes away
/// a little after `close()` returns (iroh: once every clone is dropped),
/// so a restart can find its own port taken: up to 75 ms on a busy PC
/// (measured 2026-12-28).
const REBIND_FOR: Duration = Duration::from_secs(2);
const REBIND_EVERY: Duration = Duration::from_millis(20);

/// Index exchange and chunk transfer.
pub const SYNC_ALPN: &[u8] = b"syncmax/sync/1";
/// Pairing a device. Version 2: either side may give the folder (M4).
pub const PAIR_ALPN: &[u8] = b"syncmax/pair/2";
/// Telling who else is in a folder (D61). Version 2 also tells who was
/// taken out (D62); version 1 would read those as members.
pub const MEMBERS_ALPN: &[u8] = b"syncmax/members/2";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("bind: {0}")]
    Bind(String),
    #[error("connect to {0}: {1}")]
    Connect(String, String),
    #[error("stream: {0}")]
    Stream(String),
    #[error("frame of {0} bytes is over the limit of {1}")]
    FrameTooBig(usize, usize),
    #[error("peer broke the protocol: {0}")]
    Protocol(String),
    #[error(transparent)]
    Crypto(#[from] syncmax_crypto::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

fn device_of(key: PublicKey) -> DeviceId {
    DeviceId(*key.as_bytes())
}

/// One device's iroh endpoint.
#[derive(Clone)]
pub struct Node {
    ep: Endpoint,
}

impl Node {
    /// Bind at `addr` (port 0 picks a free port). No relays, no address
    /// lookup, no port mapping: nothing leaves the machine unless this
    /// device dials out. A taken port is tried again for [`REBIND_FOR`].
    pub async fn bind(key: &DeviceKey, addr: SocketAddr) -> Result<Self> {
        let started = Instant::now();
        let mut waited = false;
        loop {
            match Self::bind_once(key, addr).await {
                Err(Error::Bind(_)) if addr.port() != 0 && started.elapsed() < REBIND_FOR => {
                    waited = true;
                    tokio::time::sleep(REBIND_EVERY).await;
                }
                Ok(node) => {
                    if waited {
                        syncmax_types::log!(
                            "the port was still in use; it is free now",
                            "{addr} after {:?}",
                            started.elapsed()
                        );
                    }
                    return Ok(node);
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn bind_once(key: &DeviceKey, addr: SocketAddr) -> Result<Self> {
        let ep = Endpoint::builder(presets::Minimal)
            .secret_key(key.secret().clone())
            .relay_mode(RelayMode::Disabled)
            .clear_address_lookup()
            .net_report_config(NetReportConfig::minimal())
            .alpns(vec![
                SYNC_ALPN.to_vec(),
                PAIR_ALPN.to_vec(),
                MEMBERS_ALPN.to_vec(),
            ])
            .transport_config(
                QuicTransportConfig::builder()
                    .max_idle_timeout(Some(IDLE.try_into().expect("10 s fits")))
                    .build(),
            )
            .clear_ip_transports()
            .bind_addr(addr)
            .map_err(|e| Error::Bind(e.to_string()))?
            .bind()
            .await
            .map_err(|e| Error::Bind(e.to_string()))?;
        Ok(Self { ep })
    }

    pub fn id(&self) -> DeviceId {
        device_of(self.ep.id())
    }

    /// The sockets this node listens on, with the real port.
    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        self.ep.bound_sockets()
    }

    /// Connect to `peer` at `addr` and send `opening`, which says what the
    /// link is for (a folder id; empty for pairing). QUIC's handshake proves
    /// the other end holds `peer`'s key.
    pub async fn dial(
        &self,
        peer: DeviceId,
        addr: SocketAddr,
        alpn: &[u8],
        opening: &[u8],
    ) -> Result<Link> {
        let key = PublicKey::from_bytes(peer.as_bytes())
            .map_err(|e| Error::Connect(peer.short(), e.to_string()))?;
        let conn = self
            .ep
            .connect(EndpointAddr::new(key).with_ip_addr(addr), alpn)
            .await
            .map_err(|e| Error::Connect(peer.short(), e.to_string()))?;
        let (send, recv) = conn
            .open_bi()
            .await
            .map_err(|e| Error::Stream(e.to_string()))?;
        let mut link = Link::new(conn, send, recv, opening.to_vec());
        // QUIC opens a stream only when data flows, so the opening frame
        // also makes the peer's accept return.
        link.writer.send(opening).await?;
        Ok(link)
    }

    /// The next incoming connection, or None once the node is closed.
    /// Check `Link::remote`, `Link::alpn` and `Link::opening` before
    /// trusting it.
    pub async fn accept(&self) -> Option<Result<Link>> {
        let incoming = self.ep.accept().await?;
        Some(
            async move {
                let conn = incoming
                    .await
                    .map_err(|e| Error::Connect("incoming".into(), e.to_string()))?;
                let (send, recv) = conn
                    .accept_bi()
                    .await
                    .map_err(|e| Error::Stream(e.to_string()))?;
                let mut link = Link::new(conn, send, recv, Vec::new());
                link.opening = link.reader.recv_max(MAX_OPENING).await?.ok_or_else(|| {
                    Error::Protocol("stream closed before its opening frame".into())
                })?;
                Ok(link)
            }
            .await,
        )
    }

    /// Close every connection and stop listening.
    pub async fn close(&self) {
        self.ep.close().await;
    }
}

/// A framed stream to one peer.
pub struct Link {
    pub remote: DeviceId,
    pub alpn: Vec<u8>,
    /// The first frame the dialer sent: what the link is for.
    pub opening: Vec<u8>,
    conn: Connection,
    pub writer: FrameWriter,
    pub reader: FrameReader,
}

impl Link {
    fn new(
        conn: Connection,
        send: iroh::endpoint::SendStream,
        recv: iroh::endpoint::RecvStream,
        opening: Vec<u8>,
    ) -> Self {
        Self {
            remote: device_of(conn.remote_id()),
            alpn: conn.alpn().to_vec(),
            opening,
            conn,
            writer: FrameWriter::new(send),
            reader: FrameReader::new(recv),
        }
    }

    pub async fn send(&mut self, frame: &[u8]) -> Result<()> {
        self.writer.send(frame).await
    }

    /// The next frame, or None when the peer finished the stream.
    pub async fn recv(&mut self) -> Result<Option<Vec<u8>>> {
        self.reader.recv().await
    }

    /// UDP bytes (sent, received) on this connection, headers included.
    pub fn udp_bytes(&self) -> (u64, u64) {
        let s = self.conn.stats();
        (s.udp_tx.bytes, s.udp_rx.bytes)
    }

    /// A handle that can close the connection after the link is split.
    pub fn closer(&self) -> Closer {
        Closer(self.conn.clone())
    }

    /// Split into halves that two tasks can drive at once.
    pub fn split(self) -> (FrameWriter, FrameReader, Closer) {
        (self.writer, self.reader, Closer(self.conn))
    }
}

#[derive(Clone)]
pub struct Closer(Connection);

impl Closer {
    pub fn close(&self, reason: &str) {
        self.0.close(0u32.into(), reason.as_bytes());
    }

    /// Wait until the connection is closed, by either side or by a timeout.
    pub async fn closed(&self) {
        self.0.closed().await;
    }

    pub fn udp_bytes(&self) -> (u64, u64) {
        let s = self.0.stats();
        (s.udp_tx.bytes, s.udp_rx.bytes)
    }
}
