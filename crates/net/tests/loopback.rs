//! Step 6 check (plan): two endpoints on loopback pair, then exchange frames.

use std::net::SocketAddr;
use std::time::Duration;

use syncmax_crypto::pair::{Grant, PairSecret};
use syncmax_crypto::{DeviceKey, DeviceRecord, FolderKey};
use syncmax_net::pair::{self, PairCode};
use syncmax_net::{Error, MAX_FRAME, Node, PAIR_ALPN, SYNC_ALPN};
use syncmax_types::FolderId;

const LOOPBACK: &str = "127.0.0.1:0";
const LIMIT: Duration = Duration::from_secs(20);

async fn node() -> (DeviceKey, Node) {
    let key = DeviceKey::generate();
    let node = Node::bind(&key, LOOPBACK.parse().unwrap()).await.unwrap();
    (key, node)
}

fn addr(n: &Node) -> SocketAddr {
    n.local_addrs()[0]
}

fn grant(by: &DeviceKey, new: syncmax_types::DeviceId, name: &str) -> Grant {
    let rec = |device, name: &str| {
        DeviceRecord {
            device,
            name: name.into(),
            added_by: by.id(),
            added_at: 1,
        }
        .sign(by)
    };
    Grant {
        folder: FolderId([3; 16]),
        folder_key: FolderKey([4; 32]),
        folder_name: "Docs".into(),
        records: vec![rec(new, name), rec(by.id(), "desk")],
    }
}

/// Run the listener side for one connection and return its result.
async fn listen_once(node: Node, secret: PairSecret) -> syncmax_net::Result<pair::Paired> {
    let mut link = node.accept().await.expect("open")?;
    assert_eq!(link.alpn, PAIR_ALPN);
    pair::listen(&mut link, node.id(), &secret, "laptop").await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn devices_pair_with_the_right_code() {
    let (_, new) = node().await;
    let (old_key, old) = node().await;
    let secret = PairSecret::generate();
    let code = PairCode {
        device: new.id(),
        addr: addr(&new),
        secret: secret.clone(),
    };
    let listener = tokio::spawn(listen_once(new.clone(), secret));
    let code: PairCode = code.to_string().parse().unwrap();
    let old_addr = addr(&old);
    let dial = pair::dial(&old, &code, Some(old_addr), |n| {
        grant(&old_key, code.device, n)
    });
    let name = tokio::time::timeout(LIMIT, dial)
        .await
        .expect("in time")
        .unwrap();
    assert_eq!(name, "laptop");
    let paired = tokio::time::timeout(LIMIT, listener)
        .await
        .expect("in time")
        .unwrap()
        .unwrap();
    assert_eq!(paired.dialer, old.id());
    assert_eq!(paired.dialer_addr, Some(old_addr));
    let got = paired.grant;
    assert_eq!(got.folder_name, "Docs");
    assert_eq!(got.folder_key, FolderKey([4; 32]));
    assert!(got.records.iter().any(|r| r.record.device == new.id()));
    old.close().await;
    new.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wrong_code_fails_on_both_sides() {
    let (_, new) = node().await;
    let (old_key, old) = node().await;
    let listener = tokio::spawn(listen_once(new.clone(), PairSecret::generate()));
    let code = PairCode {
        device: new.id(),
        addr: addr(&new),
        secret: PairSecret::generate(),
    };
    let dial = pair::dial(&old, &code, None, |n| grant(&old_key, code.device, n));
    let dialed = tokio::time::timeout(LIMIT, dial).await.expect("in time");
    assert!(matches!(dialed, Err(Error::Crypto(_))), "{dialed:?}");
    let heard = tokio::time::timeout(LIMIT, listener)
        .await
        .expect("in time")
        .unwrap();
    assert!(heard.is_err(), "listener must not accept a grant");
    old.close().await;
    new.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn frames_cross_both_ways_and_oversize_is_refused() {
    let (_, a) = node().await;
    let (_, b) = node().await;
    let b2 = b.clone();
    let server = tokio::spawn(async move {
        let mut link = b2.accept().await.expect("open").unwrap();
        assert_eq!(link.alpn, SYNC_ALPN);
        assert_eq!(link.opening, b"folder");
        let mut seen = Vec::new();
        while let Some(f) = link.recv().await.unwrap() {
            link.send(&f).await.unwrap();
            seen.push(f.len());
        }
        link.writer.finish().unwrap();
        link.closer().closed().await;
        (link.remote, seen)
    });
    let mut link = a
        .dial(b.id(), addr(&b), SYNC_ALPN, b"folder")
        .await
        .unwrap();
    assert_eq!(link.remote, b.id());
    let big: Vec<u8> = (0..5 << 20).map(|i| (i % 251) as u8).collect();
    for f in [&b"hello"[..], &[], &big] {
        link.send(f).await.unwrap();
        assert_eq!(link.recv().await.unwrap().as_deref(), Some(f));
    }
    assert!(matches!(
        link.send(&vec![0; MAX_FRAME + 1]).await,
        Err(Error::FrameTooBig(..))
    ));
    link.writer.finish().unwrap();
    assert_eq!(link.recv().await.unwrap(), None);
    let (sent, _) = link.udp_bytes();
    assert!(sent > 5 << 20, "iroh counted {sent} bytes sent");
    link.closer().close("done");
    let (remote, seen) = tokio::time::timeout(LIMIT, server).await.unwrap().unwrap();
    assert_eq!(remote, a.id());
    assert_eq!(seen, vec![5, 0, 5 << 20]);
    a.close().await;
    b.close().await;
}
