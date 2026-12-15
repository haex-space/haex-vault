use super::*;

fn classes(addrs: &[&str]) -> AddressClasses {
    let parsed: Vec<SocketAddr> = addrs.iter().map(|a| a.parse().unwrap()).collect();
    AddressClasses::of(&parsed)
}

#[test]
fn a_phone_on_wifi_and_mobile_data_is_told_apart_by_its_classes() {
    let phone = classes(&[
        "192.168.1.227:40000",
        "10.137.96.144:40000",
        "[2a00:fbc:ec7b:aa76::2]:40000",
        "[2a00:fbc:f607:a180::2]:40000",
        "[fe80::4071:36ff:fe88:c6de]:40000",
    ]);

    assert_eq!(phone.total(), 5);
    assert_eq!(
        phone.describe(),
        "2 private IPv4, 1 link-local IPv6, 2 public IPv6"
    );
}

#[test]
fn every_class_is_counted_where_it_belongs() {
    let all = classes(&[
        "10.0.0.1:1",
        "172.16.0.1:1",
        "172.31.255.1:1",
        "192.168.0.1:1",
        "100.64.0.1:1",
        "100.127.255.1:1",
        "8.8.8.8:1",
        "100.128.0.1:1",
        "172.32.0.1:1",
        "[fe80::1]:1",
        "[fd00::1]:1",
        "[2001:db8::1]:1",
        "127.0.0.1:1",
        "169.254.1.1:1",
        "[::1]:1",
    ]);

    assert_eq!(
        all.describe(),
        "4 private IPv4, 2 shared-space IPv4, 3 public IPv4, 1 link-local IPv6, \
         1 unique-local IPv6, 1 public IPv6, 3 other"
    );
}

#[test]
fn an_ipv4_address_mapped_into_ipv6_counts_as_ipv4() {
    assert_eq!(
        classes(&["[::ffff:192.168.1.5]:1"]).describe(),
        "1 private IPv4"
    );
}

#[test]
fn no_address_says_none() {
    assert_eq!(classes(&[]).describe(), "none");
    assert_eq!(classes(&[]).total(), 0);
}

#[test]
fn the_description_carries_counts_and_class_names_only() {
    let line = classes(&["192.168.1.227:40000", "[2a00:fbc:ec7b:aa76::2]:40000"]).describe();

    assert!(!line.contains("192"), "{line}");
    assert!(!line.contains("2a00"), "{line}");
    assert!(!line.contains("40000"), "{line}");
}

#[test]
fn one_address_has_one_class_name() {
    let name = |a: &str| AddressClasses::class_name(&a.parse().unwrap());

    assert_eq!(name("192.168.1.227:40000"), "private IPv4");
    assert_eq!(name("[2a00:fbc:ec7b:aa76::2]:40000"), "public IPv6");
    assert_eq!(name("127.0.0.1:1"), "other");
}
