//! The registry of every iroh connection and the classification of its path (spec 106, research
//! R1).

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::stream;
use iroh::{RelayMode, TransportAddr};
use tokio::sync::mpsc;

use super::*;
use crate::sync::endpoint::{NodeConfig, SyncNode};
use crate::sync::test_support::Member;

fn ip(text: &str) -> TransportAddr {
    TransportAddr::Ip(SocketAddr::new(
        text.parse::<IpAddr>().expect("address"),
        4433,
    ))
}

fn class_of(text: &str) -> ConnectionPath {
    classify(Some(&ip(text)))
}

#[test]
fn private_link_local_and_loopback_addresses_are_the_local_network() {
    for address in [
        "10.0.0.1",
        "10.255.255.254",
        "172.16.0.1",
        "172.31.255.254",
        "192.168.1.20",
        "169.254.10.10",
        "127.0.0.1",
        "fc00::1",
        "fd12:3456::7",
        "fe80::1",
        "::1",
    ] {
        assert_eq!(class_of(address), ConnectionPath::Local, "{address}");
    }
}

#[test]
fn public_addresses_are_the_internet() {
    for address in [
        "8.8.8.8",
        "93.184.216.34",
        "172.32.0.1",
        "2001:4860:4860::8888",
    ] {
        assert_eq!(class_of(address), ConnectionPath::Internet, "{address}");
    }
}

/// An overlay network (Tailscale and the like) is not the local network: documented in research R1.
#[test]
fn the_shared_address_space_is_not_shown_as_the_local_network() {
    assert_eq!(class_of("100.64.0.1"), ConnectionPath::Internet);
    assert_eq!(class_of("100.127.255.254"), ConnectionPath::Internet);
}

#[test]
fn an_address_mapped_into_ipv6_is_classified_as_the_address_inside() {
    assert_eq!(class_of("::ffff:192.168.1.5"), ConnectionPath::Local);
    assert_eq!(class_of("::ffff:8.8.8.8"), ConnectionPath::Internet);
}

#[test]
fn a_relay_is_named_by_its_host_and_nothing_else() {
    let url: iroh::RelayUrl = "https://relay.example.org:8443/path?key=secret"
        .parse()
        .expect("url");
    assert_eq!(
        classify(Some(&TransportAddr::Relay(url))),
        ConnectionPath::Relay {
            host: "relay.example.org".into()
        }
    );
}

#[test]
fn no_selected_path_is_none() {
    assert_eq!(classify(None), ConnectionPath::None);
}

#[test]
fn the_purpose_comes_from_the_alpn_and_an_unknown_one_has_none() {
    use crate::sync::wire::{EXT_PEER_ALPN, FILES_ALPN, LINK_ALPN, SYNC_ALPN};
    assert_eq!(purpose_of(SYNC_ALPN), Some(Purpose::Sync));
    assert_eq!(purpose_of(FILES_ALPN), Some(Purpose::Files));
    assert_eq!(purpose_of(EXT_PEER_ALPN), Some(Purpose::Extensions));
    assert_eq!(purpose_of(LINK_ALPN), Some(Purpose::Link));
    assert_eq!(
        purpose_of(crate::sync::wire::LINK_RESUME_ALPN),
        Some(Purpose::Link)
    );
    assert_eq!(purpose_of(b"haex-nobody/1"), None, "never guessed as sync");
}

// The registry, with a fake feed of path changes.

const REMOTE_A: [u8; 32] = [1; 32];
const REMOTE_B: [u8; 32] = [2; 32];

fn registry_with_log() -> (Arc<ConnectionRegistry>, Arc<Mutex<Vec<String>>>) {
    let registry = Arc::new(ConnectionRegistry::default());
    let log = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&log);
    registry.on_change(Arc::new(move |remote| {
        sink.lock().expect("lock").push(remote);
    }));
    (registry, log)
}

fn remote_hex(remote: [u8; 32]) -> String {
    crate::sync::keys::hex(&remote)
}

#[tokio::test]
async fn an_entry_appears_with_the_snapshot_and_changes_with_the_selected_path() {
    let (registry, log) = registry_with_log();
    let (feed_tx, feed_rx) = mpsc::unbounded_channel();
    let following = {
        let registry = Arc::clone(&registry);
        tokio::spawn(async move {
            let feed = from_channel(feed_rx);
            follow(
                &registry,
                7,
                REMOTE_A,
                Purpose::Sync,
                ConnectionPath::Relay {
                    host: "relay.example.org".into(),
                },
                feed,
            )
            .await;
        })
    };

    wait_until(|| registry.entries_of(None).len() == 1).await;
    assert_eq!(
        registry.entries_of(None)[0].path,
        ConnectionPath::Relay {
            host: "relay.example.org".into()
        }
    );
    assert_eq!(*log.lock().expect("lock"), [remote_hex(REMOTE_A)]);

    feed_tx.send(ConnectionPath::Local).expect("send");
    wait_until(|| registry.entries_of(None)[0].path == ConnectionPath::Local).await;
    assert_eq!(
        *log.lock().expect("lock"),
        [remote_hex(REMOTE_A), remote_hex(REMOTE_A)],
        "the change names the remote"
    );

    feed_tx.send(ConnectionPath::Local).expect("send");
    drop(feed_tx);
    following.await.expect("the feed ends");
    assert!(
        registry.entries_of(None).is_empty(),
        "removed when the feed ends"
    );
    assert_eq!(
        log.lock().expect("lock").len(),
        3,
        "a repeated class is no change; the removal is"
    );
}

/// Adapts a channel to the stream `follow` reads, so a test can feed it step by step.
fn from_channel(
    mut receiver: mpsc::UnboundedReceiver<ConnectionPath>,
) -> impl futures::Stream<Item = ConnectionPath> {
    stream::poll_fn(move |cx| receiver.poll_recv(cx))
}

async fn wait_until(done: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the registry catches up");
}

#[tokio::test]
async fn two_connections_to_one_remote_are_two_entries() {
    let (registry, _log) = registry_with_log();
    let (tx_sync, rx_sync) = mpsc::unbounded_channel();
    let (tx_files, rx_files) = mpsc::unbounded_channel();
    let spawn = |key, purpose, path, rx| {
        let registry = Arc::clone(&registry);
        tokio::spawn(async move {
            follow(&registry, key, REMOTE_A, purpose, path, from_channel(rx)).await;
        })
    };
    let one = spawn(1, Purpose::Sync, ConnectionPath::Local, rx_sync);
    let two = spawn(2, Purpose::Files, ConnectionPath::Internet, rx_files);
    wait_until(|| registry.entries_of(None).len() == 2).await;

    let entries = registry.entries_of(Some(&REMOTE_A));
    let purposes: Vec<_> = entries.iter().map(|e| e.purpose).collect();
    assert!(purposes.contains(&Purpose::Sync) && purposes.contains(&Purpose::Files));

    drop(tx_sync);
    one.await.expect("ends");
    assert_eq!(
        registry.entries_of(None).len(),
        1,
        "only the closed one is gone"
    );
    drop(tx_files);
    two.await.expect("ends");
}

#[tokio::test]
async fn the_entries_of_one_remote_are_only_that_remotes() {
    let (registry, _log) = registry_with_log();
    let hold_a = tokio::spawn({
        let registry = Arc::clone(&registry);
        async move {
            follow(
                &registry,
                1,
                REMOTE_A,
                Purpose::Sync,
                ConnectionPath::Local,
                stream::pending(),
            )
            .await;
        }
    });
    let hold_b = tokio::spawn({
        let registry = Arc::clone(&registry);
        async move {
            follow(
                &registry,
                2,
                REMOTE_B,
                Purpose::Sync,
                ConnectionPath::Internet,
                stream::pending(),
            )
            .await;
        }
    });
    wait_until(|| registry.entries_of(None).len() == 2).await;

    let of_a = registry.entries_of(Some(&REMOTE_A));
    assert_eq!(of_a.len(), 1);
    assert_eq!(of_a[0].remote_id, remote_hex(REMOTE_A));
    assert_eq!(of_a[0].path, ConnectionPath::Local);
    assert!(
        registry.entries_of(Some(&[9; 32])).is_empty(),
        "an unknown remote has none"
    );
    hold_a.abort();
    hold_b.abort();
}

// Two real endpoints on loopback.

async fn start(member: &Member) -> SyncNode {
    SyncNode::bind(
        Arc::clone(&member.device.replica),
        member.keys.clone(),
        member.vault,
        NodeConfig {
            relay_mode: RelayMode::Disabled,
            bind_addr: Some((std::net::Ipv4Addr::LOCALHOST, 0).into()),
            session: None,
        },
        Arc::new(|_tables| {}),
    )
    .await
    .expect("bind")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_real_connection_is_listed_on_both_sides_and_gone_when_it_closes() {
    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);
    let (a, b) = (start(&main).await, start(&linked).await);

    a.connect(b.addr()).await.expect("connect");

    let seen = |node: &SyncNode, other: &Member| {
        node.connections().entries_of(Some(&other.keys.endpoint_id))
    };
    tokio::time::timeout(Duration::from_secs(20), async {
        while seen(&a, &linked).is_empty() || seen(&b, &main).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("both sides list the connection");
    for entries in [seen(&a, &linked), seen(&b, &main)] {
        assert_eq!(entries.len(), 1, "one entry per connection: {entries:?}");
        assert_eq!(entries[0].purpose, Purpose::Sync);
        assert_eq!(entries[0].path, ConnectionPath::Local, "loopback is local");
    }

    a.shutdown().await;
    tokio::time::timeout(Duration::from_secs(20), async {
        while !seen(&b, &main).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("no entry is left once the connection closed");
    b.shutdown().await;
}

#[test]
fn a_link_path_line_names_the_class_and_the_time_and_no_address() {
    let line = path_line("opened", &ip("192.168.1.227"), Duration::from_millis(1250));

    assert_eq!(line, "sync: link path opened after 1.2 s: private IPv4");
    assert!(!line.contains("192.168"), "{line}");
    assert!(!line.contains("4433"), "{line}");
}

#[test]
fn a_relay_path_line_says_relay_and_not_its_host() {
    let relay = TransportAddr::Relay("https://euc1-1.relay.n0.iroh.link./".parse().expect("url"));
    let line = path_line("selected", &relay, Duration::from_secs(0));

    assert_eq!(line, "sync: link path selected after 0.0 s: relay");
}

#[test]
fn the_public_ipv6_path_of_a_mobile_network_is_told_from_the_local_one() {
    let line = path_line(
        "closed",
        &ip("2a00:fbc:ec7b:aa76::2"),
        Duration::from_secs(7),
    );

    assert_eq!(line, "sync: link path closed after 7.0 s: public IPv6");
}
