use super::*;
use crate::sync::link::address_classes::AddressClasses;

fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

fn timings() -> LinkTimings {
    let mut timings = LinkTimings::default();
    timings.first_page(secs(1.3));
    timings.page(4_000_000, secs(0.30), secs(0.08));
    timings.page(4_000_000, secs(0.20), secs(0.12));
    timings.page(1_000_000, secs(0.10), secs(0.02));
    timings
}

#[test]
fn pages_are_counted_and_their_times_summed() {
    let timings = timings();

    assert_eq!(timings.pages, 3);
    assert_eq!(timings.bytes, 9_000_000);
    assert_eq!(timings.waited, secs(0.60));
    assert_eq!(timings.worked, secs(0.22));
}

#[test]
fn only_the_first_page_sets_the_time_to_the_first_page() {
    let mut timings = LinkTimings::default();
    timings.first_page(secs(1.3));
    timings.first_page(secs(9.0));

    assert_eq!(timings.first_page, Some(secs(1.3)));
}

#[test]
fn a_path_that_turned_direct_names_the_time_and_the_class() {
    let mut path = PathTimeline::default();
    path.observe(secs(0.0), &ConnectionPath::None);
    path.observe(secs(0.2), &ConnectionPath::Relay { host: "r".into() });
    path.observe(secs(0.9), &ConnectionPath::Local);
    path.observe(secs(1.5), &ConnectionPath::Local);

    assert_eq!(path.summary(), "path local after 0.9 s");
}

#[test]
fn the_first_direct_time_is_kept_when_the_path_goes_back_to_a_relay() {
    let mut path = PathTimeline::default();
    path.observe(secs(0.5), &ConnectionPath::Internet);
    path.observe(secs(2.0), &ConnectionPath::Relay { host: "r".into() });

    assert_eq!(path.summary(), "path internet after 0.5 s, now a relay");
}

#[test]
fn a_path_that_never_turned_direct_says_so() {
    let mut path = PathTimeline::default();
    path.observe(secs(0.1), &ConnectionPath::Relay { host: "r".into() });
    path.observe(secs(30.0), &ConnectionPath::Relay { host: "r".into() });

    assert_eq!(path.summary(), "path stayed a relay");
}

#[test]
fn no_observation_at_all_says_no_path() {
    assert_eq!(PathTimeline::default().summary(), "no path seen");
}

#[test]
fn the_line_names_both_sides_of_the_time() {
    let mut path = PathTimeline::default();
    path.observe(secs(0.4), &ConnectionPath::Local);

    let line = timings().line("joining", Outcome::Linked, secs(38.2), &path);

    assert_eq!(
        line,
        "sync: link (joining) linked: 9000000 bytes in 3 pages over 38.2 s; first page after 1.3 s; \
         path local after 0.4 s; waited 0.6 s for the other side, worked 0.2 s on the pages"
    );
}

#[test]
fn a_link_that_ended_without_a_page_has_no_first_page_time() {
    let line = LinkTimings::default().line(
        "hosting",
        Outcome::Failed,
        secs(2.0),
        &PathTimeline::default(),
    );

    assert!(line.contains("no page"), "{line}");
    assert!(line.contains("failed"), "{line}");
    assert!(line.contains("0 bytes in 0 pages"), "{line}");
}

fn classes(addrs: &[&str]) -> AddressClasses {
    let parsed: Vec<std::net::SocketAddr> = addrs.iter().map(|a| a.parse().unwrap()).collect();
    AddressClasses::of(&parsed)
}

#[test]
fn a_relay_that_persists_gives_the_counts_and_the_settings_that_decide_the_path() {
    let none = classes(&[]);
    let line = relay_reason(&none, &none, true, "default", "not required");

    assert_eq!(
        line,
        "sync: link path is still a relay after 5 s: 0 direct addresses offered (none), \
         this device has 0 (none), endpoint bound to one address: yes, iroh-Relays: default, \
         local network permission: not required"
    );
}

#[test]
fn the_reason_line_names_the_classes_of_both_sides_and_no_address() {
    let offered = classes(&["10.137.96.144:4000", "[2a00:fbc:ec7b:aa76::2]:4000"]);
    let own = classes(&["192.168.1.70:5000", "172.17.0.1:5000", "172.18.0.1:5000"]);
    let line = relay_reason(&offered, &own, false, "disabled", "denied");

    assert!(
        line.contains("2 direct addresses offered (1 private IPv4, 1 public IPv6)"),
        "{line}"
    );
    assert!(
        line.contains("this device has 3 (3 private IPv4)"),
        "{line}"
    );
    assert!(line.contains("bound to one address: no"), "{line}");
    assert!(line.ends_with("local network permission: denied"), "{line}");
    assert!(!line.contains("192.168"), "{line}");
    assert!(!line.contains("2a00"), "{line}");
}

#[test]
fn seconds_show_one_decimal_and_a_long_time_stays_in_seconds() {
    assert_eq!(seconds(secs(0.04)), "0.0 s");
    assert_eq!(seconds(secs(0.05)), "0.1 s");
    assert_eq!(seconds(secs(125.0)), "125.0 s");
}
