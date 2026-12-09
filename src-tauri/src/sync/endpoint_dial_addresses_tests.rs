//! The dial address built from the relay list.

use super::*;
use crate::sync::endpoint::connection::with_relays;
use iroh::RelayConfig;

/// Spec 105 (research R1): the address a dial uses holds every relay of the list.
#[test]
fn the_dial_address_holds_every_relay_of_the_list_once() {
    let direct: std::net::SocketAddr = "192.0.2.7:4000".parse().unwrap();
    let named = EndpointAddr::new(endpoint_id(1))
        .with_relay_url(relay("https://one.example"))
        .with_ip_addr(direct);
    let list = [
        relay("https://one.example"),
        relay("https://two.example"),
        relay("https://three.example"),
    ];

    let merged = with_relays(named, &list);

    let mut relays: Vec<String> = merged.relay_urls().map(ToString::to_string).collect();
    relays.sort();
    assert_eq!(
        relays,
        vec![
            "https://one.example/".to_string(),
            "https://three.example/".to_string(),
            "https://two.example/".to_string()
        ],
        "every relay of the list once, the one the address named included"
    );
    assert_eq!(
        merged.ip_addrs().copied().collect::<Vec<_>>(),
        vec![direct],
        "what the address named besides stays"
    );
}

#[test]
fn an_address_with_only_an_endpoint_id_gets_the_relays() {
    let merged = with_relays(
        EndpointAddr::new(endpoint_id(2)),
        &[relay("https://a.example"), relay("https://b.example")],
    );
    assert_eq!(merged.relay_urls().count(), 2);
}

#[test]
fn without_a_list_the_address_stays_as_it_is() {
    let named = EndpointAddr::new(endpoint_id(3)).with_relay_url(relay("https://one.example"));
    assert_eq!(with_relays(named.clone(), &[]), named);
}

/// Spec 105 (US2): ten relays and entries that answer nothing build an address without a
/// network and without a duplicate. How long the connect takes is the rig's case.
#[test]
fn a_long_list_with_dead_entries_builds_one_address() {
    let mut list: Vec<RelayUrl> = (0..10)
        .map(|n| relay(&format!("https://relay-{n}.example")))
        .collect();
    list.push(relay("http://127.0.0.1:1")); // nothing listens: connection refused
    list.push(relay("https://192.0.2.1:7842")); // TEST-NET-1: nobody answers
    list.push(relay("https://relay-3.example")); // named twice

    let merged = with_relays(EndpointAddr::new(endpoint_id(4)), &list);

    assert_eq!(merged.relay_urls().count(), 12);
}

/// Spec 105 (US2): dials are counted by the address they were asked for, not by the relays that
/// are merged in later, so a long list does not multiply them.
#[tokio::test]
async fn a_dial_is_counted_once_per_address_however_long_the_relay_list_is() {
    let member = Member::genesis();
    let node = start(&member).await.node;
    node.set_dial_relays(
        (0..10)
            .map(|n| relay(&format!("http://127.0.0.1:{}", 2 + n)))
            .collect(),
    );
    let addr = EndpointAddr::new(endpoint_id(5));

    node.dial(addr.clone());
    node.dial(addr.clone());

    {
        let dialing = node.inner.dialing.lock().unwrap();
        assert_eq!(dialing.len(), 1);
        assert!(dialing.contains(&addr));
    }
    node.shutdown().await;
}

/// A dial that runs before the servers follower's first pass still names the bind-time relays.
#[tokio::test]
async fn the_dial_relays_start_as_the_bind_time_relays() {
    let member = Member::genesis();
    let relay_url = relay("https://one.example");
    let node = SyncNode::bind(
        Arc::clone(&member.device.replica),
        member.keys.clone(),
        member.vault,
        NodeConfig {
            relay_mode: RelayMode::Custom(iroh::RelayMap::from_iter([RelayConfig::from(
                relay_url.clone(),
            )])),
            bind_addr: Some((std::net::Ipv4Addr::LOCALHOST, 0).into()),
            session: None,
        },
        Arc::new(|_| {}),
    )
    .await
    .expect("bind");
    assert_eq!(
        *node.inner.dial_relays.lock().unwrap(),
        vec![relay_url],
        "the dial relays are the bind-time ones"
    );
    node.shutdown().await;

    let without = start(&Member::genesis()).await.node;
    assert!(
        without.inner.dial_relays.lock().unwrap().is_empty(),
        "an empty relay map stays empty"
    );
    without.shutdown().await;
}
