use super::*;
use crate::sync::servers::{default_iroh_relays, default_nostr_relays, ServerConfig};

fn urls(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn without_changes_the_plan_is_the_effective_lists() {
    let config = ServerConfig::default();
    let plan = relay_plan(&config);
    assert_eq!(plan.nostr, default_nostr_relays());
    assert_eq!(plan.iroh_map, default_iroh_relays());
    assert_eq!(plan.iroh_dial, default_iroh_relays());
}

#[test]
fn added_and_switched_off_servers_follow_the_person() {
    let config = ServerConfig {
        nostr_relays: urls(&["wss://relay.example.org"]),
        iroh_relays: urls(&["https://iroh.example.org"]),
        disabled: urls(&["wss://relay.damus.io"]),
    };
    let plan = relay_plan(&config);
    assert!(plan.nostr.contains(&"wss://relay.example.org".to_string()));
    assert!(!plan.nostr.contains(&"wss://relay.damus.io".to_string()));
    assert!(plan
        .iroh_map
        .contains(&"https://iroh.example.org".to_string()));
}

#[test]
fn no_iroh_relay_in_use_gives_an_empty_map() {
    let config = ServerConfig::only(urls(&["wss://relay.example.org"]), Vec::new());
    let plan = relay_plan(&config);
    assert!(plan.iroh_map.is_empty());
    assert_eq!(plan.nostr, urls(&["wss://relay.example.org"]));
}

#[test]
fn an_address_that_is_not_a_server_of_its_kind_is_dropped() {
    let config = ServerConfig::only(
        urls(&[
            "wss://relay.example.org",
            "https://not-a-websocket.example.org",
            "not a url",
        ]),
        urls(&["https://iroh.example.org", "wss://not-http.example.org", ""]),
    );
    let plan = relay_plan(&config);
    assert_eq!(plan.nostr, urls(&["wss://relay.example.org"]));
    assert_eq!(plan.iroh_map, urls(&["https://iroh.example.org"]));
}
