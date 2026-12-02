use super::*;
use crate::sync::servers::{default_iroh_relays, default_nostr_relays, ServerConfig};

fn urls(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

const NOW: u64 = 1_800_000_000_000;

/// The plan with no record.
fn plan(config: &ServerConfig) -> RelayPlan {
    relay_plan(config, PlanInputs::default())
}

fn grace(nostr: &[&str], iroh: &[&str]) -> Grace {
    Grace {
        started_ms: NOW,
        ends_ms: NOW + GRACE_PERIOD_MS,
        nostr: urls(nostr),
        iroh: urls(iroh),
    }
}

fn inputs(grace: &Grace) -> PlanInputs<'_> {
    PlanInputs {
        grace: Some(grace),
        all_applied: false,
        home_missing: false,
        now_ms: NOW + 1,
    }
}

#[test]
fn without_changes_the_plan_is_the_effective_lists() {
    let config = ServerConfig::default();
    let plan = plan(&config);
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
    let plan = plan(&config);
    assert!(plan.nostr.contains(&"wss://relay.example.org".to_string()));
    assert!(!plan.nostr.contains(&"wss://relay.damus.io".to_string()));
    assert!(plan
        .iroh_map
        .contains(&"https://iroh.example.org".to_string()));
}

#[test]
fn no_iroh_relay_in_use_gives_an_empty_map() {
    let config = ServerConfig::only(urls(&["wss://relay.example.org"]), Vec::new());
    let plan = plan(&config);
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
    let plan = plan(&config);
    assert_eq!(plan.nostr, urls(&["wss://relay.example.org"]));
    assert_eq!(plan.iroh_map, urls(&["https://iroh.example.org"]));
}

// Spec 105 (data-model.md, "Applied marker"): devices of different app versions compare these
// values, so a refactor must not change them.
#[test]
fn the_config_hash_is_a_fixed_value() {
    let config = ServerConfig {
        nostr_relays: urls(&["wss://b.example", "wss://a.example"]),
        iroh_relays: urls(&["https://i.example"]),
        disabled: urls(&["wss://relay.damus.io"]),
    };
    assert_eq!(
        config_hash(&config),
        "bf7dbd6d2591785aca4f75c274c2e449227216c3c66ea69c981e78427a676788"
    );
    assert_eq!(
        config_hash(&ServerConfig {
            nostr_relays: Vec::new(),
            iroh_relays: Vec::new(),
            disabled: Vec::new(),
        }),
        "1a115ea32e925265b93ae45cfe7ead4b68cb3f114515f10d65e6b66f18b0e0f1"
    );
}

#[test]
fn the_order_of_the_entries_does_not_change_the_hash_and_switching_a_server_off_does() {
    let config = ServerConfig {
        nostr_relays: urls(&["wss://a.example", "wss://b.example", "wss://a.example"]),
        iroh_relays: Vec::new(),
        disabled: Vec::new(),
    };
    let reordered = ServerConfig {
        nostr_relays: urls(&["wss://b.example", "wss://a.example"]),
        ..config.clone()
    };
    assert_eq!(config_hash(&config), config_hash(&reordered));

    let switched_off = ServerConfig {
        disabled: default_nostr_relays().into_iter().take(1).collect(),
        ..config.clone()
    };
    assert_ne!(config_hash(&config), config_hash(&switched_off));
}

fn only(nostr: &[&str], iroh: &[&str]) -> ServerConfig {
    ServerConfig::only(urls(nostr), urls(iroh))
}

#[test]
fn removing_an_iroh_relay_keeps_the_iroh_set_before_the_change_and_no_nostr_relay() {
    let before = only(
        &["wss://n.example"],
        &["https://a.example", "https://b.example"],
    );
    let after = only(&["wss://n.example"], &["https://b.example"]);

    let record = record_change(&before, &after, None, NOW).expect("a relay was removed");

    assert_eq!(
        record.iroh,
        urls(&["https://a.example", "https://b.example"])
    );
    assert!(record.nostr.is_empty());
    assert_eq!(record.started_ms, NOW);
    assert_eq!(record.ends_ms, NOW + GRACE_PERIOD_MS);
}

#[test]
fn removing_a_nostr_relay_keeps_the_nostr_set_before_the_change_and_no_iroh_relay() {
    let before = only(
        &["wss://a.example", "wss://b.example"],
        &["https://i.example"],
    );
    let after = only(&["wss://b.example"], &["https://i.example"]);

    let record = record_change(&before, &after, None, NOW).expect("a relay was removed");

    assert_eq!(record.nostr, urls(&["wss://a.example", "wss://b.example"]));
    assert!(record.iroh.is_empty());
}

#[test]
fn switching_a_built_in_server_off_starts_a_grace_period_too() {
    let before = ServerConfig::default();
    let after = ServerConfig {
        disabled: default_nostr_relays().into_iter().take(1).collect(),
        ..ServerConfig::default()
    };

    let record = record_change(&before, &after, None, NOW).expect("a server was switched off");

    assert_eq!(record.nostr, default_nostr_relays());
    assert!(record.iroh.is_empty());
}

#[test]
fn a_change_that_only_adds_creates_no_record() {
    let before = only(&["wss://a.example"], &["https://a.example"]);
    let after = only(
        &["wss://a.example", "wss://b.example"],
        &["https://a.example", "https://b.example"],
    );
    assert_eq!(record_change(&before, &after, None, NOW), None);
}

#[test]
fn a_second_removing_change_merges_the_lists_and_restarts_the_clock() {
    let earlier = grace(&["wss://old.example"], &["https://old.example"]);
    let before = only(
        &["wss://a.example", "wss://b.example"],
        &["https://i.example"],
    );
    let after = only(&["wss://b.example"], &["https://i.example"]);
    let later = NOW + 5 * 24 * 60 * 60 * 1000;

    let record =
        record_change(&before, &after, Some(&earlier), later).expect("a relay was removed");

    assert_eq!(
        record.nostr,
        urls(&["wss://a.example", "wss://b.example", "wss://old.example"])
    );
    assert_eq!(
        record.iroh,
        urls(&["https://old.example"]),
        "an iroh relay of the earlier record stays although this change removed none"
    );
    assert_eq!(record.started_ms, later);
    assert_eq!(record.ends_ms, later + GRACE_PERIOD_MS);
}

#[test]
fn an_ended_record_is_not_merged() {
    let earlier = grace(&["wss://old.example"], &[]);
    let before = only(&["wss://a.example", "wss://b.example"], &[]);
    let after = only(&["wss://b.example"], &[]);

    let record = record_change(&before, &after, Some(&earlier), NOW + GRACE_PERIOD_MS + 1)
        .expect("a relay was removed");

    assert_eq!(record.nostr, urls(&["wss://a.example", "wss://b.example"]));
}

#[test]
fn a_record_holds_at_most_twenty_entries_per_list() {
    let many: Vec<String> = (0..30).map(|n| format!("https://r{n}.example")).collect();
    let before = ServerConfig::only(Vec::new(), many.clone());
    let after = ServerConfig::only(Vec::new(), Vec::new());

    let record = record_change(&before, &after, None, NOW).expect("relays were removed");

    assert_eq!(record.iroh.len(), MAX_RELAYS);
    assert_eq!(record.iroh, many[..MAX_RELAYS]);
}

#[test]
fn what_is_phased_out_is_the_record_minus_the_lists() {
    let record = grace(
        &["wss://a.example", "wss://b.example"],
        &["https://a.example"],
    );
    let config = only(&["wss://b.example"], &["https://a.example"]);

    let phased_out = record.phased_out(&config);

    assert_eq!(phased_out.nostr, urls(&["wss://a.example"]));
    assert!(phased_out.iroh.is_empty());
}

#[test]
fn a_live_record_adds_its_relays_to_the_nostr_set_and_the_dial_set() {
    let record = grace(&["wss://old.example"], &["https://old.example"]);
    let config = only(&["wss://new.example"], &["https://new.example"]);

    let plan = relay_plan(&config, inputs(&record));

    assert_eq!(
        plan.nostr,
        urls(&["wss://new.example", "wss://old.example"])
    );
    assert_eq!(
        plan.iroh_dial,
        urls(&["https://new.example", "https://old.example"])
    );
}

#[test]
fn a_live_record_with_iroh_relays_limits_the_endpoint_to_them() {
    let record = grace(&[], &["https://old.example"]);
    let config = only(&[], &["https://new.example"]);

    let plan = relay_plan(&config, inputs(&record));

    assert_eq!(plan.iroh_map, urls(&["https://old.example"]));
}

#[test]
fn a_record_without_iroh_relays_leaves_the_endpoint_on_the_lists() {
    let record = grace(&["wss://old.example"], &[]);
    let config = only(&["wss://new.example"], &["https://new.example"]);

    let plan = relay_plan(&config, inputs(&record));

    assert_eq!(plan.iroh_map, urls(&["https://new.example"]));
}

#[test]
fn without_a_home_relay_the_map_holds_the_old_and_the_new_relays() {
    let record = grace(&[], &["https://old.example"]);
    let config = only(&[], &["https://new.example"]);

    let plan = relay_plan(
        &config,
        PlanInputs {
            home_missing: true,
            ..inputs(&record)
        },
    );

    assert_eq!(
        plan.iroh_map,
        urls(&["https://old.example", "https://new.example"])
    );
}

#[test]
fn a_record_that_is_not_live_changes_nothing() {
    let record = grace(&["wss://old.example"], &["https://old.example"]);
    let config = only(&["wss://new.example"], &["https://new.example"]);
    let expected = plan(&config);

    let expired = PlanInputs {
        now_ms: record.ends_ms,
        ..inputs(&record)
    };
    let applied = PlanInputs {
        all_applied: true,
        ..inputs(&record)
    };
    // Every relay of the record is in the lists again.
    let back = only(&["wss://old.example"], &["https://old.example"]);

    assert_eq!(relay_plan(&config, expired), expected);
    assert_eq!(relay_plan(&config, applied), expected);
    assert_eq!(relay_plan(&back, inputs(&record)), plan(&back));
    assert!(!record.is_live(&back, NOW + 1, false));
}

#[test]
fn an_address_in_the_record_that_is_no_server_of_its_kind_is_left_out() {
    let record = grace(
        &["wss://old.example", "https://not-a-websocket.example"],
        &["https://old.example", "wss://not-http.example"],
    );
    let config = only(&["wss://new.example"], &["https://new.example"]);

    let plan = relay_plan(&config, inputs(&record));

    assert_eq!(
        plan.nostr,
        urls(&["wss://new.example", "wss://old.example"])
    );
    assert_eq!(plan.iroh_map, urls(&["https://old.example"]));
}

#[test]
fn the_nostr_set_and_the_dial_set_hold_at_most_twenty_entries() {
    let many: Vec<String> = (0..20).map(|n| format!("https://r{n}.example")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let record = grace(&[], &refs);
    let config = only(&[], &["https://new.example"]);

    let plan = relay_plan(&config, inputs(&record));

    assert_eq!(plan.iroh_dial.len(), MAX_RELAYS);
    assert_eq!(plan.iroh_dial[0], "https://new.example");
}
