//! Tests for the address classes (spec 123 FR-011, US3 scenario 5). Every message names the input
//! and the class it got.

use std::net::IpAddr;

use super::AddressClass::{self, LocalNetwork, Loopback, Public};

fn class(address: &str) -> AddressClass {
    let ip: IpAddr = address
        .parse()
        .unwrap_or_else(|error| panic!("{address} is no address: {error}"));
    AddressClass::of_ip(ip)
}

fn expect(class_wanted: AddressClass, addresses: &[&str]) {
    for address in addresses {
        assert_eq!(
            class(address),
            class_wanted,
            "{address} should be {class_wanted:?}, got {:?}",
            class(address)
        );
    }
}

#[test]
fn the_edges_of_the_loopback_ranges() {
    expect(
        Loopback,
        &[
            "127.0.0.0",
            "127.0.0.1",
            "127.255.255.255",
            "0.0.0.0",
            "0.255.255.255",
            "::1",
            "::",
        ],
    );
    expect(Public, &["126.255.255.255", "128.0.0.0", "1.0.0.0"]);
}

#[test]
fn the_edges_of_the_private_ranges() {
    expect(
        LocalNetwork,
        &[
            "10.0.0.0",
            "10.255.255.255",
            "172.16.0.0",
            "172.31.255.255",
            "192.168.0.0",
            "192.168.255.255",
            "169.254.0.1",
            "169.254.255.255",
        ],
    );
    expect(
        Public,
        &[
            "9.255.255.255",
            "11.0.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.167.255.255",
            "192.169.0.0",
            "169.253.255.255",
            "169.255.0.0",
        ],
    );
}

#[test]
fn the_shared_address_space_of_carrier_nat_and_tailscale_is_the_own_network() {
    expect(
        LocalNetwork,
        &["100.64.0.0", "100.100.1.1", "100.127.255.255"],
    );
    expect(Public, &["100.63.255.255", "100.128.0.0"]);
}

#[test]
fn the_ipv6_ranges() {
    expect(
        LocalNetwork,
        &[
            "fc00::1",
            "fdff:ffff::1",
            "fe80::1",
            "febf::1",
            "fec0::1",
            "feff::1",
        ],
    );
    expect(
        Public,
        &["fe00::1", "fbff::1", "2001:db8::1", "2606:4700::1111"],
    );
}

#[test]
fn an_embedded_ipv4_address_has_the_class_of_that_address() {
    expect(
        Loopback,
        &[
            "::ffff:127.0.0.1",
            "::ffff:0.0.0.0",
            "::ffff:127.255.255.255",
        ],
    );
    expect(
        LocalNetwork,
        &[
            // A translator carries these away from this device: never loopback (FR-011).
            "::127.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b::7fff:ffff",
            "64:ff9b::",
            "64:ff9b::1",
            "::0.0.0.2",
            "::0.255.255.255",
            "::ffff:10.0.0.1",
            "::10.0.0.1",
            "64:ff9b::a00:1",
            "64:ff9b::c0a8:101",
            "::ffff:100.64.0.1",
        ],
    );
    expect(
        Public,
        &[
            "::ffff:8.8.8.8",
            "::8.8.8.8",
            "64:ff9b::808:808",
            "64:ff9b:1::1",
        ],
    );
}

#[test]
fn the_notations_a_url_normalises_are_loopback() {
    for address in [
        "ws://127.1/",
        "ws://2130706433/",
        "ws://0x7f.0.0.1/",
        "ws://0177.0.0.1/",
        "wss://127.0.0.1:8443/",
        "ws://[::ffff:127.0.0.1]/",
        "ws://[::1]/",
        "http://017700000001/",
    ] {
        let url = url::Url::parse(address).unwrap_or_else(|error| panic!("{address}: {error}"));
        let ip = match url.host() {
            Some(url::Host::Ipv4(v4)) => IpAddr::V4(v4),
            Some(url::Host::Ipv6(v6)) => IpAddr::V6(v6),
            other => panic!("{address} should parse to an address, got {other:?}"),
        };
        assert_eq!(
            AddressClass::of_ip(ip),
            Loopback,
            "{address} parsed to {ip}, which should be loopback"
        );
    }
}

#[test]
fn a_name_is_loopback_only_below_localhost() {
    for name in [
        "localhost",
        "LOCALHOST",
        "localhost.",
        "app.localhost",
        "a.b.localhost.",
    ] {
        assert_eq!(
            AddressClass::of_host_name(name),
            Some(Loopback),
            "{name} should be loopback by name"
        );
    }
    for name in [
        "example.org",
        "mylocalhost",
        "localhost.example.org",
        "nas.local",
        "",
    ] {
        assert_eq!(
            AddressClass::of_host_name(name),
            None,
            "{name} is decided by the address it resolves to"
        );
    }
}
