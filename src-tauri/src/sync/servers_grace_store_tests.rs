use super::*;
use crate::storage::query;
use crate::sync::servers_grace::{RelayKind, GRACE_PERIOD_MS};
use crate::sync::test_support::Member;

const NOW: u64 = 1_800_000_000_000;

fn urls(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn only(nostr: &[&str], iroh: &[&str]) -> ServerConfig {
    ServerConfig::only(urls(nostr), urls(iroh))
}

fn store(member: &Member, config: &ServerConfig, now_ms: u64) {
    let own = member.keys.device_pubkey;
    member
        .device
        .db()
        .write(|tx| store_change(tx, config, Some(&own), now_ms))
        .expect("store the lists");
}

/// Stores `config` without a record, as the vault stood before the change under test.
fn seed(member: &Member, config: &ServerConfig) {
    member
        .device
        .db()
        .write(|tx| servers::write(tx, config))
        .expect("seed the lists");
}

fn grace_of(member: &Member) -> Option<Grace> {
    query::read(member.device.db(), |r| read_grace(r)).expect("read the record")
}

fn config_of(member: &Member) -> ServerConfig {
    query::read(member.device.db(), |r| servers::read(r)).expect("read the lists")
}

/// A vault of two devices: `main` and a linked one the list names.
fn two_devices() -> (Member, Member) {
    let main = Member::genesis();
    let other = Member::join(&main);
    main.add(&other);
    (main, other)
}

#[test]
fn a_vault_of_one_device_keeps_the_lists_and_no_record() {
    let member = Member::genesis();
    store(&member, &only(&["wss://a.example"], &[]), NOW);
    store(&member, &only(&["wss://b.example"], &[]), NOW);

    assert_eq!(
        config_of(&member).nostr_relays,
        urls(&["wss://b.example"]),
        "the lists are stored"
    );
    assert_eq!(grace_of(&member), None, "nobody can be left behind");
}

#[test]
fn removing_a_relay_with_another_device_listed_stores_the_record_with_the_lists() {
    let (main, _other) = two_devices();
    seed(&main, &only(&["wss://a.example"], &["https://i.example"]));
    store(
        &main,
        &only(&["wss://b.example"], &["https://i.example"]),
        NOW + 1,
    );

    let record = grace_of(&main).expect("a relay was removed");

    assert_eq!(record.nostr, urls(&["wss://a.example"]));
    assert!(record.iroh.is_empty());
    assert_eq!(record.ends_ms, NOW + 1 + GRACE_PERIOD_MS);
    assert_eq!(config_of(&main).nostr_relays, urls(&["wss://b.example"]));
}

#[test]
fn a_change_that_removes_nothing_leaves_the_record_as_it_is() {
    let (main, _other) = two_devices();
    seed(&main, &only(&["wss://a.example"], &[]));
    store(&main, &only(&["wss://b.example"], &[]), NOW + 1);
    let record = grace_of(&main).expect("a relay was removed");

    store(
        &main,
        &only(&["wss://b.example", "wss://c.example"], &[]),
        NOW + 2,
    );

    assert_eq!(
        grace_of(&main),
        Some(record),
        "adding a relay keeps the record"
    );
}

#[test]
fn a_record_that_does_not_decode_reads_as_none_and_foreign_addresses_are_dropped() {
    let member = Member::genesis();
    let write = |value: &str| {
        member
            .device
            .db()
            .write(|tx| {
                preferences::insert_or_update(tx, PrefScope::Vault, PREF_GRACE, value).map(|_| ())
            })
            .expect("write the record");
    };

    write("not json");
    assert_eq!(grace_of(&member), None);

    write(
        r#"{"startedMs":1,"endsMs":2,"nostr":["wss://ok.example","https://no.example"],"iroh":["https://ok.example","wss://no.example"]}"#,
    );
    let record = grace_of(&member).expect("the record decodes");
    assert_eq!(record.nostr, urls(&["wss://ok.example"]));
    assert_eq!(record.iroh, urls(&["https://ok.example"]));
}

#[test]
fn the_marker_key_names_the_device_in_lowercase_hex_and_is_a_valid_key() {
    let key = marker_key(&[0xAB; 32]);
    assert_eq!(key, format!("sync.servers.applied.{}", "ab".repeat(32)));
    assert!(preferences::validate_key(&key).is_ok());
}

#[test]
fn another_device_counts_as_applied_only_with_a_marker_of_the_current_hash() {
    let (main, other) = two_devices();
    let own = main.keys.device_pubkey;
    let config = only(&["wss://a.example"], &[]);
    store(&main, &config, NOW);
    let check = || {
        let stored = config_of(&main);
        query::read(main.device.db(), |r| applied_by_others(r, &stored, &own))
            .expect("read the markers")
    };
    assert_eq!(check(), (false, true), "a missing marker has not applied");

    let mark = |hash: &str| {
        let other_key = other.keys.device_pubkey;
        main.device
            .db()
            .write(|tx| write_marker(tx, &other_key, hash).map(|_| ()))
            .expect("write the marker");
    };
    mark("0000");
    assert_eq!(check(), (false, true), "an old hash has not applied");

    mark(&config_hash(&config_of(&main)));
    assert_eq!(check(), (true, true));
}

#[test]
fn a_removed_device_and_this_device_do_not_count() {
    let (main, other) = two_devices();
    let own = main.keys.device_pubkey;
    store(&main, &only(&["wss://a.example"], &[]), NOW);
    let (removed_key, removed_uuid) = (other.keys.device_pubkey, other.device.db().device_id());
    main.issue_list(|mut list| {
        list.devices.retain(|d| d.device_pubkey != removed_key);
        list.removed.push(crate::sync::device_list::RemovedDevice {
            device_pubkey: removed_key,
            vault_device_uuid: removed_uuid,
            limit_hlc: String::new(),
            removed_at: 3,
        });
        list
    });

    let stored = config_of(&main);
    let applied = query::read(main.device.db(), |r| applied_by_others(r, &stored, &own))
        .expect("read the markers");

    assert_eq!(applied, (true, false), "the only listed device is this one");
}

#[test]
fn a_marker_is_written_only_when_it_differs() {
    let member = Member::genesis();
    let own = member.keys.device_pubkey;
    let write = |hash: &str| {
        member
            .device
            .db()
            .write(|tx| write_marker(tx, &own, hash))
            .expect("write the marker")
    };

    assert!(write("aa"), "the first marker is written");
    assert!(!write("aa"), "the same marker is not written again");
    assert!(write("bb"), "a new hash is written");
}

/// Two devices with `main` having removed one Nostr-Relay and one iroh-Relay at `NOW`.
fn two_removed() -> (Member, Member) {
    let (main, other) = two_devices();
    seed(
        &main,
        &only(
            &["wss://old.example", "wss://keep.example"],
            &["https://old.example", "https://keep.example"],
        ),
    );
    store(
        &main,
        &only(&["wss://keep.example"], &["https://keep.example"]),
        NOW,
    );
    (main, other)
}

fn live_of(member: &Member, now_ms: u64) -> Option<(u64, crate::sync::servers_grace::PhasedOut)> {
    let own = member.keys.device_pubkey;
    query::read(member.device.db(), |r| {
        live_phased_out(r, Some(&own), now_ms)
    })
    .expect("read the phased-out relays")
}

fn end(member: &Member, kind: RelayKind, url: &str) -> bool {
    let url = url.to_string();
    member
        .device
        .db()
        .write(move |tx| end_relay(tx, kind, &url))
        .expect("end the relay")
}

#[test]
fn the_phased_out_relays_are_the_record_minus_the_lists_with_the_end_date() {
    let (main, _other) = two_removed();

    let (ends, phased) = live_of(&main, NOW + 1).expect("a live record");

    assert_eq!(ends, NOW + GRACE_PERIOD_MS);
    assert_eq!(phased.nostr, urls(&["wss://old.example"]));
    assert_eq!(phased.iroh, urls(&["https://old.example"]));
}

#[test]
fn no_relay_is_phased_out_after_the_date_without_a_record_or_once_everyone_applied() {
    let (main, other) = two_removed();
    assert_eq!(
        live_of(&main, NOW + GRACE_PERIOD_MS),
        None,
        "the date passed"
    );

    let (alone, _) = (Member::genesis(), ());
    assert_eq!(live_of(&alone, NOW), None, "no record");

    let hash = config_hash(&config_of(&main));
    let key = other.keys.device_pubkey;
    main.device
        .db()
        .write(|tx| write_marker(tx, &key, &hash).map(|_| ()))
        .expect("write the marker");
    assert_eq!(live_of(&main, NOW + 1), None, "every other device applied");
}

#[test]
fn a_relay_that_is_back_in_the_list_is_not_phased_out() {
    let (main, _other) = two_removed();
    store(
        &main,
        &only(
            &["wss://keep.example", "wss://old.example"],
            &["https://keep.example"],
        ),
        NOW + 1,
    );

    let (_, phased) = live_of(&main, NOW + 2).expect("the iroh relay is still phased out");

    assert!(
        phased.nostr.is_empty(),
        "back in the list: {:?}",
        phased.nostr
    );
    assert_eq!(phased.iroh, urls(&["https://old.example"]));
}

#[test]
fn ending_one_relay_keeps_the_others_and_ending_the_last_removes_the_record() {
    let (main, _other) = two_removed();

    assert!(end(&main, RelayKind::Nostr, "wss://old.example"));
    let (_, phased) = live_of(&main, NOW + 1).expect("the iroh relay is left");
    assert!(phased.nostr.is_empty());
    assert_eq!(phased.iroh, urls(&["https://old.example"]));

    assert!(end(&main, RelayKind::Iroh, "https://old.example"));
    assert_eq!(grace_of(&main), None, "nothing is left to wait for");
}

#[test]
fn a_relay_that_is_not_phased_out_cannot_be_ended() {
    let (main, _other) = two_removed();
    let before = grace_of(&main);

    assert!(
        !end(&main, RelayKind::Nostr, "wss://keep.example"),
        "in the list"
    );
    assert!(
        !end(&main, RelayKind::Nostr, "https://old.example"),
        "other kind"
    );
    assert!(
        !end(&main, RelayKind::Iroh, "https://unknown.example"),
        "unknown"
    );
    assert_eq!(grace_of(&main), before, "nothing changed");

    let (alone, _) = (Member::genesis(), ());
    assert!(
        !end(&alone, RelayKind::Nostr, "wss://old.example"),
        "no record"
    );
}
