use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use iroh::RelayMode;

use super::*;
use crate::sync::endpoint::{NodeConfig, SyncNode};
use crate::sync::test_support::Member;

/// Binds `member`'s endpoint on loopback with no iroh-Relay.
async fn bind_loopback(member: &Member) -> SyncNode {
    SyncNode::bind(
        Arc::clone(&member.device.replica),
        member.keys.clone(),
        member.vault,
        NodeConfig {
            relay_mode: RelayMode::Disabled,
            bind_addr: Some((Ipv4Addr::LOCALHOST, 0).into()),
            session: None,
        },
        Arc::new(|_| {}),
    )
    .await
    .expect("bind")
}

#[tokio::test]
async fn reconnect_dials_a_listed_device_presence_has_an_address_for() {
    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);
    linked.device.pull_from(&main.device);

    let main_node = bind_loopback(&main).await;
    let linked_node = bind_loopback(&linked).await;
    let main_addr = main_node.addr();

    linked
        .device
        .db()
        .write(|tx| presence::record_seen(tx, &main.keys.device_pubkey, 1, Some(&main_addr)))
        .expect("record presence");

    assert!(linked_node.connected().is_empty());
    reconnect_missing(&linked_node, &linked.device.replica);

    tokio::time::timeout(Duration::from_secs(5), async {
        while linked_node.connected().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("reconnect dials the address presence recorded");
    assert_eq!(linked_node.connected(), vec![main.keys.device_pubkey]);
}

#[tokio::test]
async fn reconnect_ignores_a_device_no_longer_on_the_list() {
    let main = Member::genesis();
    let stranger = Member::genesis();
    let main_node = bind_loopback(&main).await;

    main.device
        .db()
        .write(|tx| {
            presence::record_seen(tx, &stranger.keys.device_pubkey, 1, Some(&main_node.addr()))
        })
        .expect("record presence");

    // No panic, no connection attempt worth waiting for: the stranger is
    // not on `main`'s device list.
    reconnect_missing(&main_node, &main.device.replica);
    assert!(main_node.connected().is_empty());
}

/// A listed device that is gone keeps its dial waiting for the connect
/// timeout. Dials run apart, so the device that is there is reached at once
/// instead of after that wait.
#[tokio::test]
async fn a_device_that_is_gone_does_not_hold_up_the_others() {
    let main = Member::genesis();
    let (first, second) = (Member::join(&main), Member::join(&main));
    // The one that is gone comes first in any order the rows are read in.
    let (gone, there) = if first.keys.device_pubkey < second.keys.device_pubkey {
        (first, second)
    } else {
        (second, first)
    };
    main.add(&gone);
    main.add(&there);
    there.device.pull_from(&main.device);

    let main_node = bind_loopback(&main).await;
    let there_node = bind_loopback(&there).await;
    // A socket that takes the dial's packets and never answers.
    let silent = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let gone_addr = iroh::EndpointAddr::new(
        iroh::EndpointId::from_bytes(&gone.keys.endpoint_id).expect("endpoint id"),
    )
    .with_ip_addr(silent.local_addr().expect("addr"));
    main.device
        .db()
        .write(|tx| {
            presence::record_seen(tx, &gone.keys.device_pubkey, 1, Some(&gone_addr))?;
            presence::record_seen(tx, &there.keys.device_pubkey, 1, Some(&there_node.addr()))
        })
        .expect("record presence");

    reconnect_missing(&main_node, &main.device.replica);

    tokio::time::timeout(Duration::from_secs(5), async {
        while main_node.connected().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the device that is there is reached without waiting for the one that is gone");
    assert_eq!(main_node.connected(), vec![there.keys.device_pubkey]);
}

/// A device that restarted is reachable at a new address while the dial to
/// its old one still waits for the connect timeout; the new one is dialed at
/// once.
#[tokio::test]
async fn a_device_back_at_a_new_address_is_dialed_while_the_old_dial_waits() {
    let main = Member::genesis();
    let linked = Member::join(&main);
    main.add(&linked);
    linked.device.pull_from(&main.device);

    let main_node = bind_loopback(&main).await;
    let linked_node = bind_loopback(&linked).await;
    // The address of its previous process: takes the dial's packets and never answers.
    let silent = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let old_addr = iroh::EndpointAddr::new(
        iroh::EndpointId::from_bytes(&linked.keys.endpoint_id).expect("endpoint id"),
    )
    .with_ip_addr(silent.local_addr().expect("addr"));
    let record = |addr: &iroh::EndpointAddr| {
        main.device
            .db()
            .write(|tx| presence::record_seen(tx, &linked.keys.device_pubkey, 1, Some(addr)))
            .expect("record presence");
    };
    record(&old_addr);
    reconnect_missing(&main_node, &main.device.replica);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        main_node.connected().is_empty(),
        "the old address answers nothing"
    );

    record(&linked_node.addr());
    reconnect_missing(&main_node, &main.device.replica);

    tokio::time::timeout(Duration::from_secs(5), async {
        while main_node.connected().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the new address is dialed without waiting for the old dial");
    assert_eq!(main_node.connected(), vec![linked.keys.device_pubkey]);
}

fn endpoint_of(seed: u8) -> [u8; 32] {
    *iroh::SecretKey::from_bytes(&[seed; 32]).public().as_bytes()
}

fn row(device: [u8; 32], addr: Option<iroh::EndpointAddr>) -> presence::StoredPresence {
    presence::StoredPresence {
        device_pubkey: device,
        last_seen_ms: 1,
        endpoint_addr: addr,
    }
}

/// Spec 105 (research R1): a listed device that presence never reported is dialed too; its
/// endpoint id comes from the device list, the relays join in the dial.
#[test]
fn a_listed_device_without_a_presence_row_is_dialed_at_its_endpoint_id() {
    let (own, heard, unheard) = ([1u8; 32], [2u8; 32], [3u8; 32]);
    let listed = [
        (own, endpoint_of(10)),
        (heard, endpoint_of(11)),
        (unheard, endpoint_of(12)),
    ];
    let stored = iroh::EndpointAddr::new(iroh::EndpointId::from_bytes(&endpoint_of(11)).unwrap())
        .with_ip_addr("192.0.2.8:4000".parse().unwrap());
    let rows = [row(heard, Some(stored.clone()))];

    let targets = dial_targets(&listed, &rows, &own, &Default::default());

    assert_eq!(targets.len(), 2, "this device is not dialed");
    assert!(
        targets.contains(&stored),
        "a stored address is dialed as stored"
    );
    let bare = iroh::EndpointAddr::new(iroh::EndpointId::from_bytes(&endpoint_of(12)).unwrap());
    assert!(
        targets.contains(&bare),
        "a device never heard is dialed at its endpoint id"
    );
}

#[test]
fn a_connected_device_and_a_device_the_list_does_not_name_are_not_dialed() {
    let (own, connected, stranger) = ([1u8; 32], [2u8; 32], [3u8; 32]);
    let listed = [(own, endpoint_of(10)), (connected, endpoint_of(11))];
    let rows = [row(
        stranger,
        Some(iroh::EndpointAddr::new(
            iroh::EndpointId::from_bytes(&endpoint_of(13)).unwrap(),
        )),
    )];
    let connected_set: std::collections::HashSet<[u8; 32]> = [connected].into_iter().collect();

    assert!(dial_targets(&listed, &rows, &own, &connected_set).is_empty());
}

#[test]
fn a_device_whose_listed_endpoint_is_not_a_key_is_left_out() {
    let (own, broken) = ([1u8; 32], [2u8; 32]);
    // 32 bytes that are no point on the curve; the first of the repeated-byte keys that is none.
    let not_a_key = (0u8..=255)
        .map(|byte| [byte; 32])
        .find(|key| iroh::EndpointId::from_bytes(key).is_err())
        .expect("some repeated-byte key is no endpoint id");
    let listed = [(own, endpoint_of(10)), (broken, not_a_key)];
    assert!(dial_targets(&listed, &[], &own, &Default::default()).is_empty());
}
