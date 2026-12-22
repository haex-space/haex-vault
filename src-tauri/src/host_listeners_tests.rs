//! Tests for the set of the host's own ports (spec 123 FR-015). Ports come from the OS (port 0)
//! so the tests never collide with each other or with a running app.

use super::{bind_std, bind_tcp, is_own, is_own_interface_address, reaches_own_listener_with};
use crate::net_class::AddressClass::{self, LocalNetwork, Loopback, Public};
use std::net::IpAddr;

fn is_own_port(port: u16) -> bool {
    is_own(Loopback, port)
}

#[tokio::test]
async fn a_bound_port_is_own_until_the_listener_is_dropped() {
    let listener = bind_tcp(("127.0.0.1", 0)).await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    assert!(is_own_port(port), "port {port} is bound and should be own");
    drop(listener);
    assert!(
        !is_own_port(port),
        "port {port} was released and should no longer be own"
    );
}

#[tokio::test]
async fn port_zero_records_the_port_the_system_chose() {
    let listener = bind_tcp(("127.0.0.1", 0)).await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    assert_ne!(port, 0, "the system should have chosen a port");
    assert!(is_own_port(port), "the chosen port {port} should be own");
}

#[tokio::test]
async fn a_port_with_two_listeners_stays_own_until_both_end() {
    let v4 = bind_tcp(("127.0.0.1", 0)).await.expect("bind v4");
    let port = v4.local_addr().expect("address").port();
    // The same port on the IPv6 loopback; a device without IPv6 loopback has nothing to test.
    let Ok(v6) = bind_tcp(("::1", port)).await else {
        return;
    };
    drop(v4);
    assert!(
        is_own_port(port),
        "port {port} still has the IPv6 listener and should stay own"
    );
    drop(v6);
    assert!(!is_own_port(port), "port {port} has no listener left");
}

#[test]
fn a_blocking_listener_counts_too() {
    let listener = bind_std("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    assert!(is_own_port(port), "port {port} is bound and should be own");
    drop(listener);
    assert!(!is_own_port(port), "port {port} was released");
}

#[tokio::test]
async fn a_port_nobody_listens_on_is_not_own() {
    // Bind and drop to learn a port that is free now.
    let free = {
        let listener = bind_tcp(("127.0.0.1", 0)).await.expect("bind");
        listener.local_addr().expect("address").port()
    };
    assert!(!is_own_port(free), "port {free} has no listener");
}

#[tokio::test]
async fn a_loopback_listener_is_not_reachable_through_a_network_address() {
    let listener = bind_tcp(("127.0.0.1", 0)).await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    assert!(is_own(Loopback, port), "{Loopback:?} port {port}");
    assert!(
        !is_own(LocalNetwork, port),
        "a loopback-only listener on {port} should not refuse a device in the network"
    );
    assert!(!is_own(Public, port), "{Public:?} port {port}");
}

#[tokio::test]
async fn an_unspecified_bind_is_reachable_through_a_network_address() {
    let listener = bind_tcp(("0.0.0.0", 0)).await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let seen: Vec<(AddressClass, bool)> = [Loopback, LocalNetwork, Public]
        .into_iter()
        .map(|class| (class, is_own(class, port)))
        .collect();
    assert_eq!(
        seen,
        vec![(Loopback, true), (LocalNetwork, true), (Public, false)],
        "answers for the wildcard listener on port {port}"
    );
    drop(listener);
    assert!(!is_own(LocalNetwork, port), "port {port} was released");
}

const PUBLIC_OWN: &str = "2001:db8::7";

fn ip(text: &str) -> IpAddr {
    text.parse().expect("address")
}

#[tokio::test]
async fn a_public_address_of_the_device_reaches_a_listener_open_to_the_network() {
    let listener = bind_tcp(("0.0.0.0", 0)).await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    assert!(
        reaches_own_listener_with(ip(PUBLIC_OWN), port, |address| address == ip(PUBLIC_OWN)),
        "the device's own public address on port {port} reaches the wildcard listener"
    );
    assert!(
        !reaches_own_listener_with(ip("2001:db8::8"), port, |address| address == ip(PUBLIC_OWN)),
        "another public host with the same port number is not the host's own listener"
    );
}

#[tokio::test]
async fn a_public_address_of_the_device_does_not_reach_a_loopback_only_listener() {
    let listener = bind_tcp(("127.0.0.1", 0)).await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    assert!(
        !reaches_own_listener_with(ip(PUBLIC_OWN), port, |_| true),
        "a listener bound to 127.0.0.1 is not reachable through another address of the device"
    );
}

#[test]
fn a_port_nobody_listens_on_never_asks_the_interfaces() {
    let asked = std::cell::Cell::new(false);
    let reached = reaches_own_listener_with(ip(PUBLIC_OWN), 1, |_| {
        asked.set(true);
        true
    });
    assert!(!reached && !asked.get());
}

#[test]
fn the_loopback_address_is_an_address_of_the_device() {
    assert!(is_own_interface_address(ip("127.0.0.1")) || is_own_interface_address(ip("::1")));
    assert!(!is_own_interface_address(ip("192.0.2.123")));
}
