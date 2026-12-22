//! Tests for the class of a `web` target (spec 123 R4, FR-012 to FR-014). Every message names the
//! target text.

use super::address_grant::{class_covers, parse_url_target, AddressNote, PortPattern};
use super::{PermissionKind, Target};
use crate::net_class::AddressClass::{self, LocalNetwork, Loopback, Public};

fn class_of(text: &str) -> Option<AddressClass> {
    parse_url_target(text).map(|pattern| pattern.class)
}

#[test]
fn the_class_is_the_marker_else_the_literal_else_localhost_else_public() {
    for (text, expected) in [
        ("loopback+http://example.org/*", Some(Loopback)),
        ("lan+https://nas.local/*", Some(LocalNetwork)),
        ("http://127.0.0.1:3791/*", Some(Loopback)),
        ("http://[::1]:3791/*", Some(Loopback)),
        ("http://192.168.1.20:8080/*", Some(LocalNetwork)),
        ("http://100.100.1.1/*", Some(LocalNetwork)),
        ("http://localhost:3791/*", Some(Loopback)),
        ("http://app.localhost/*", Some(Loopback)),
        ("http://8.8.8.8/*", Some(Public)),
        ("https://example.org/*", Some(Public)),
        ("https://nas.example.org/*", Some(Public)),
    ] {
        assert_eq!(class_of(text), expected, "{text}");
    }
}

#[test]
fn a_marker_that_contradicts_its_literal_host_is_not_understood() {
    for text in [
        "lan+http://127.0.0.1/*",
        "loopback+http://192.168.1.1/*",
        "loopback+http://8.8.8.8/*",
        "lan+http://localhost/*",
        "lan+http://[::1]/*",
        "elsewhere+https://example.org/*",
        "public+https://example.org/*",
    ] {
        assert_eq!(class_of(text), None, "{text} should be absent");
        assert_eq!(Target::parse(PermissionKind::Web, text), None, "{text}");
    }
}

#[test]
fn a_matching_marker_on_a_literal_is_fine() {
    for (text, expected) in [
        ("loopback+http://127.0.0.1/*", Loopback),
        ("lan+http://192.168.1.1/*", LocalNetwork),
        ("loopback+http://localhost/*", Loopback),
    ] {
        assert_eq!(class_of(text), Some(expected), "{text}");
    }
}

#[test]
fn all_ports_are_for_a_class_that_is_not_public() {
    for text in [
        "loopback+http://127.0.0.1:*/*",
        "lan+https://nas.local:*/*",
        "http://localhost:*/*",
        "http://192.168.1.20:*/*",
    ] {
        let pattern = parse_url_target(text).unwrap_or_else(|| panic!("{text} should parse"));
        assert_eq!(pattern.port, PortPattern::Any, "{text}");
    }
    for text in ["https://example.org:*/*", "http://8.8.8.8:*/*"] {
        assert_eq!(
            class_of(text),
            None,
            "{text}: a public target has no all-ports form"
        );
    }
}

#[test]
fn ports_are_default_exact_or_all() {
    let port = |text: &str| parse_url_target(text).expect(text).port;
    assert_eq!(port("http://127.0.0.1/*"), PortPattern::Default);
    assert_eq!(port("http://127.0.0.1:80/*"), PortPattern::Default);
    assert_eq!(port("https://127.0.0.1:443/*"), PortPattern::Default);
    assert_eq!(port("http://127.0.0.1:3791/*"), PortPattern::Exact(3791));
    assert!(parse_url_target("http://127.0.0.1:99999/*").is_none());
    assert!(parse_url_target("http://127.0.0.1:x/*").is_none());
}

#[test]
fn a_host_that_url_would_write_differently_is_not_understood() {
    for text in [
        "http://127.1/*",
        "http://2130706433/*",
        "http://[::ffff:1.2.3.4.5]/*",
        "http://[::1/*",
    ] {
        assert!(
            parse_url_target(text).is_none(),
            "{text} could never match what url writes"
        );
    }
}

#[test]
fn an_ipv6_literal_is_stored_in_its_canonical_spelling() {
    let pattern = parse_url_target("http://[0:0:0:0:0:0:0:1]:3791/*").expect("ipv6");
    assert_eq!(pattern.text(), "loopback+http://[::1]:3791/*");
}

#[test]
fn the_canonical_text_round_trips() {
    for text in [
        "loopback+http://127.0.0.1:3791/*",
        "lan+https://nas.local/*",
        "loopback+http://[::1]:*/*",
        "lan+http://192.168.1.20:8080/status",
        "https://example.org/*",
        "https://example.org:8443/api/",
        "http://*.example.org/*",
    ] {
        let pattern = parse_url_target(text).unwrap_or_else(|| panic!("{text} should parse"));
        assert_eq!(pattern.text(), text, "{text} did not round trip");
        assert_eq!(
            Target::parse(PermissionKind::Web, text),
            Some(Target::Url(pattern)),
            "{text}"
        );
    }
}

#[test]
fn a_target_without_a_marker_is_the_text_it_always_was() {
    // Stored before this feature: no marker, no migration.
    assert_eq!(class_of("https://example.org/*"), Some(Public));
    assert_eq!(
        parse_url_target("http://127.0.0.1:9000/*").map(|p| p.text()),
        Some("loopback+http://127.0.0.1:9000/*".to_owned())
    );
}

#[test]
fn domain_and_any_targets_are_public() {
    for text in ["*", "example.org", "*.example.org"] {
        let target = Target::parse(PermissionKind::Web, text).unwrap_or_else(|| panic!("{text}"));
        assert!(
            matches!(target, Target::Any | Target::Domain(_)),
            "{text}: {target:?}"
        );
    }
    // A marker only belongs to a URL target.
    assert_eq!(Target::parse(PermissionKind::Web, "lan+example.org"), None);
    assert_eq!(Target::parse(PermissionKind::Web, "loopback+*"), None);
}

#[test]
fn only_the_same_class_covers() {
    for grant in [Public, Loopback, LocalNetwork] {
        for request in [Public, Loopback, LocalNetwork] {
            assert_eq!(
                class_covers(grant, request),
                grant == request,
                "grant {grant:?} for request {request:?}"
            );
        }
    }
}

#[test]
fn a_plus_in_the_path_is_not_a_marker() {
    let pattern = parse_url_target("https://example.org/a+b/*").expect("plus in path");
    assert_eq!(pattern.class, Public);
    assert_eq!(pattern.path, "/a+b/");
}

#[test]
fn an_ipv6_literal_has_the_spelling_of_a_request_host() {
    use crate::extensions::permissions::{HostPattern, WebRequest};
    let pattern = parse_url_target("http://[::ffff:127.0.0.1]:8080/*").expect("mapped");
    let request = WebRequest::parse("http://[::ffff:127.0.0.1]:8080/").expect("request");
    assert_eq!(
        pattern.host,
        HostPattern::Exact(request.host.clone()),
        "grant host should be spelled as the request host {}",
        request.host
    );
    assert_eq!(pattern.class, Loopback);
}

#[test]
fn the_loopback_hosts_are_one_set_and_scheme_port_and_path_still_count() {
    use crate::extensions::permissions::WebRequest;
    let request = |url: &str| {
        WebRequest::parse(url)
            .unwrap_or_else(|| panic!("{url} should parse"))
            .with_class(Loopback)
    };
    for grant in [
        "http://127.0.0.1:3791/*",
        "http://localhost:3791/*",
        "http://[::1]:3791/*",
        "loopback+http://localhost:3791/*",
    ] {
        let pattern = parse_url_target(grant).unwrap_or_else(|| panic!("{grant} should parse"));
        for covered in [
            "http://127.0.0.1:3791/a",
            "http://localhost:3791/a",
            "http://localhost.:3791/a",
            "http://[::1]:3791/a",
        ] {
            assert!(
                pattern.matches(&request(covered)),
                "grant {grant} should cover {covered}"
            );
        }
        for not_covered in [
            "http://127.0.0.1:3792/a",
            "https://127.0.0.1:3791/a",
            "http://127.0.0.2:3791/a",
            "http://[::ffff:127.0.0.1]:3791/a",
            "http://app.localhost:3791/a",
        ] {
            assert!(
                !pattern.matches(&request(not_covered)),
                "grant {grant} should not cover {not_covered}"
            );
        }
    }
    let narrow = parse_url_target("http://127.0.0.1:3791/api/").expect("a path");
    assert!(
        !narrow.matches(&request("http://localhost:3791/other")),
        "the path of {narrow:?} still counts across spellings"
    );
}

#[test]
fn a_zone_identifier_is_no_address() {
    use crate::extensions::permissions::WebRequest;
    for url in [
        "http://[fe80::1%25eth0]/",
        "http://[fe80::1%eth0]/",
        "ws://[fe80::1%25eth0]:8080/",
    ] {
        assert!(
            WebRequest::parse_socket(url).is_none(),
            "{url} names an interface and should not parse"
        );
    }
    for target in [
        "lan+http://[fe80::1%25eth0]/*",
        "lan+http://[fe80::1%eth0]:8080/*",
    ] {
        assert!(
            parse_url_target(target).is_none(),
            "{target} should not be a grant"
        );
    }
}

#[test]
fn the_note_of_a_target_names_a_class_that_is_not_public_and_any_port() {
    let note = |kind, text| {
        let note = AddressNote::of(kind, text);
        (note.class_name(), note.all_ports)
    };
    let web = PermissionKind::Web;
    assert_eq!(
        note(web, "loopback+http://127.0.0.1:*/*"),
        (Some("loopback".into()), true)
    );
    assert_eq!(
        note(web, "http://127.0.0.1:3773/"),
        (Some("loopback".into()), false)
    );
    assert_eq!(
        note(web, "lan+https://nas.local:8443/*"),
        (Some("localNetwork".into()), false)
    );
    for (kind, text) in [
        (web, "https://example.org/*"),
        (web, "*"),
        (web, "example.org"),
        (web, "lan+http://127.0.0.1/"),
        (PermissionKind::Filesystem, "loopback+http://127.0.0.1/"),
    ] {
        assert_eq!(note(kind, text), (None, false), "{text}");
    }
}
