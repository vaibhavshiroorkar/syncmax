//! Step 6 check (plan): two endpoints on loopback pair, then exchange frames.

use std::net::SocketAddr;
use std::time::Duration;

use syncmax_crypto::pair::{Grant, PairSecret};
use syncmax_crypto::{DeviceKey, DeviceRecord, FolderKey};
use syncmax_net::pair::{self, Mode, PairCode};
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

/// Run the listener side for one connection and return its result. With
/// `give_by`, the listener gives a folder signed by that key.
async fn listen_once(
    node: Node,
    secret: PairSecret,
    give_by: Option<DeviceKey>,
) -> syncmax_net::Result<pair::Paired> {
    let mut link = node.accept().await.expect("open")?;
    assert_eq!(link.alpn, PAIR_ALPN);
    let dialer = link.remote;
    let give = give_by.map(|k| Box::new(move |n: &str| grant(&k, dialer, n)) as pair::MakeGrant);
    pair::listen(&mut link, node.id(), &secret, "laptop", give).await
}

fn check_grant(g: &Grant, receiver: syncmax_types::DeviceId) {
    assert_eq!(g.folder_name, "Docs");
    assert_eq!(g.folder_key, FolderKey([4; 32]));
    assert!(g.records.iter().any(|r| r.record.device == receiver));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn listener_takes_a_folder_with_the_right_code() {
    let (_, new) = node().await;
    let (old_key, old) = node().await;
    let secret = PairSecret::generate();
    let code = PairCode {
        device: new.id(),
        addr: addr(&new),
        secret: secret.clone(),
        mode: Mode::Takes,
    };
    let listener = tokio::spawn(listen_once(new.clone(), secret, None));
    let code: PairCode = code.to_string().parse().unwrap();
    let old_addr = addr(&old);
    let dial = pair::dial(&old, &code, "desk", Some(old_addr), |n| {
        grant(&old_key, code.device, n)
    });
    let dialed = tokio::time::timeout(LIMIT, dial)
        .await
        .expect("in time")
        .unwrap();
    assert_eq!(dialed.peer_name, "laptop");
    assert!(dialed.grant.is_none());
    let paired = tokio::time::timeout(LIMIT, listener)
        .await
        .expect("in time")
        .unwrap()
        .unwrap();
    assert_eq!(paired.peer, old.id());
    assert_eq!(paired.peer_name, "desk");
    assert_eq!(paired.peer_addr, Some(old_addr));
    check_grant(&paired.grant.expect("took a folder"), new.id());
    old.close().await;
    new.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn listener_gives_a_folder_to_a_dialer_without_an_address() {
    let (pc_key, pc) = node().await;
    let (_, phone) = node().await;
    let secret = PairSecret::generate();
    let code = PairCode {
        device: pc.id(),
        addr: addr(&pc),
        secret: secret.clone(),
        mode: Mode::Gives,
    };
    let listener = tokio::spawn(listen_once(pc.clone(), secret, Some(pc_key)));
    let code: PairCode = code.to_string().parse().unwrap();
    let dial = pair::dial(&phone, &code, "phone", None, |_| {
        panic!("a dialer that takes must not make a grant")
    });
    let dialed = tokio::time::timeout(LIMIT, dial)
        .await
        .expect("in time")
        .unwrap();
    assert_eq!(dialed.peer, pc.id());
    assert_eq!(dialed.peer_name, "laptop");
    check_grant(&dialed.grant.expect("took a folder"), phone.id());
    let paired = tokio::time::timeout(LIMIT, listener)
        .await
        .expect("in time")
        .unwrap()
        .unwrap();
    assert_eq!(paired.peer, phone.id());
    assert_eq!(paired.peer_name, "phone");
    assert_eq!(paired.peer_addr, None);
    assert!(paired.grant.is_none());
    pc.close().await;
    phone.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wrong_code_fails_on_both_sides() {
    let (_, new) = node().await;
    let (old_key, old) = node().await;
    let listener = tokio::spawn(listen_once(new.clone(), PairSecret::generate(), None));
    let code = PairCode {
        device: new.id(),
        addr: addr(&new),
        secret: PairSecret::generate(),
        mode: Mode::Takes,
    };
    let dial = pair::dial(&old, &code, "desk", None, |n| {
        grant(&old_key, code.device, n)
    });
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

/// A stopped node's socket closes a little after `close()` returns, so a
/// restart on the same port found it taken and syncing stayed off.
#[tokio::test]
async fn a_port_that_is_just_being_freed_can_be_bound() {
    let old = std::net::UdpSocket::bind(LOOPBACK).unwrap();
    let at = old.local_addr().unwrap();
    let freed = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(old);
    });
    let node = Node::bind(&DeviceKey::generate(), at).await.unwrap();
    assert_eq!(addr(&node), at);
    freed.join().unwrap();
}

#[tokio::test]
async fn a_port_another_program_keeps_is_an_error() {
    let other = std::net::UdpSocket::bind(LOOPBACK).unwrap();
    let at = other.local_addr().unwrap();
    let r = tokio::time::timeout(LIMIT, Node::bind(&DeviceKey::generate(), at)).await;
    assert!(matches!(r.expect("gives up"), Err(Error::Bind(_))));
}
