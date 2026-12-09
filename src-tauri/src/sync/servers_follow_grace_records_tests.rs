//! The markers and grace records that keep old relays in use.

use super::*;

#[tokio::test]
async fn the_follower_writes_this_devices_marker_and_a_vault_of_one_writes_none() {
    let alone = Member::genesis();
    let (tx, _rx) = watch::channel(Vec::<String>::new());
    let follower = ServersFollower::new(
        Arc::clone(&alone.device.replica),
        tx,
        Arc::new(tokio::sync::Notify::new()),
    );
    let recorder = Recorder {
        own: alone.keys.device_pubkey,
        ..Recorder::default()
    };
    follower
        .apply_with(
            &recorder,
            Clock {
                now_ms: NOW,
                now: std::time::Instant::now(),
            },
        )
        .await;
    let alone_marker = crate::storage::query::read(alone.device.db(), |r| {
        crate::storage::preferences::get(
            r,
            crate::storage::preferences::PrefScope::Vault,
            &store::marker_key(&alone.keys.device_pubkey),
        )
    })
    .expect("read the marker");
    assert_eq!(alone_marker, None, "nobody to tell");

    let f = fixture();
    f.store(&config(&["wss://a.example"], &[]), NOW);
    f.look(NOW, std::time::Instant::now()).await;
    let stored = crate::storage::query::read(f.main.device.db(), |r| servers::read(r))
        .expect("read the lists");
    assert_eq!(f.marker_of(&f.main), Some(config_hash(&stored)));
}

#[tokio::test]
async fn a_live_record_keeps_the_old_relays_in_use_and_limits_the_endpoint() {
    let f = fixture();
    f.seed(&config(&["wss://old.example"], &["https://old.example"]));
    f.store(
        &config(&["wss://new.example"], &["https://new.example"]),
        NOW + 1,
    );

    f.look(NOW + 2, std::time::Instant::now()).await;

    assert_eq!(
        *f.nostr.borrow(),
        urls(&["wss://new.example", "wss://old.example"]),
        "presence keeps announcing on the old Nostr-Relay"
    );
    assert_eq!(
        f.recorder.dial.lock().unwrap().last().cloned(),
        Some(vec![
            "https://new.example/".to_string(),
            "https://old.example/".to_string()
        ]),
        "every dial names the old iroh-Relay too"
    );
    let map = hosts(f.last_map());
    assert_eq!(map.len(), 1);
    assert!(
        map[0].starts_with("https://old.example"),
        "limited to the old relay, got {map:?}"
    );
    assert!(f.record().is_some(), "the record stays while it is live");
}

#[tokio::test]
async fn the_record_is_cleared_when_every_other_device_applied_the_lists() {
    let f = fixture();
    f.seed(&config(&["wss://old.example"], &["https://old.example"]));
    f.store(
        &config(&["wss://new.example"], &["https://new.example"]),
        NOW + 1,
    );
    f.look(NOW + 2, std::time::Instant::now()).await;
    assert!(f.record().is_some());

    f.other_applies();
    f.look(NOW + 3, std::time::Instant::now()).await;

    assert_eq!(f.record(), None, "nothing is left to wait for");
    assert_eq!(*f.nostr.borrow(), urls(&["wss://new.example"]));
    let map = hosts(f.last_map());
    assert!(
        map.len() == 1 && map[0].starts_with("https://new.example"),
        "got {map:?}"
    );
}

#[tokio::test]
async fn an_expired_record_is_cleared() {
    let f = fixture();
    f.seed(&config(&["wss://old.example"], &[]));
    f.store(&config(&["wss://new.example"], &[]), NOW + 1);
    let ends = f.record().expect("a record").ends_ms;

    f.look(ends, std::time::Instant::now()).await;

    assert_eq!(f.record(), None);
    assert_eq!(*f.nostr.borrow(), urls(&["wss://new.example"]));
}

#[tokio::test]
async fn without_a_home_relay_the_endpoint_is_widened_and_limited_again_when_an_old_relay_answers()
{
    let f = fixture();
    f.seed(&config(&[], &["https://old.example"]));
    f.store(&config(&[], &["https://new.example"]), NOW + 1);
    let start = std::time::Instant::now();

    f.look(NOW + 2, start).await;
    let limited = hosts(f.last_map());
    assert!(
        limited.len() == 1 && limited[0].starts_with("https://old.example"),
        "got {limited:?}"
    );

    f.look(
        NOW + 3,
        start + crate::sync::servers_home::HOME_MISSING_AFTER,
    )
    .await;
    let widened = hosts(f.last_map());
    assert_eq!(
        widened.len(),
        2,
        "the old and the new relay, got {widened:?}"
    );

    *f.recorder.home.lock().unwrap() = Some(relay("https://old.example"));
    f.look(
        NOW + 4,
        start + crate::sync::servers_home::HOME_MISSING_AFTER,
    )
    .await;
    let back = hosts(f.last_map());
    assert!(
        back.len() == 1 && back[0].starts_with("https://old.example"),
        "got {back:?}"
    );
}

#[tokio::test]
async fn the_marker_follows_a_new_list_and_tells_the_others_again() {
    let f = fixture();
    f.store(&config(&["wss://a.example"], &[]), NOW);
    f.look(NOW, std::time::Instant::now()).await;
    let first = f.marker_of(&f.main).expect("a marker");

    f.store(&config(&["wss://b.example"], &[]), NOW + 1);
    f.look(NOW + 1, std::time::Instant::now()).await;

    assert_ne!(
        f.marker_of(&f.main),
        Some(first),
        "the new lists have a new hash"
    );
}

#[tokio::test]
async fn ending_a_relay_takes_it_out_of_the_plan_at_once() {
    let f = fixture();
    f.seed(&config(&["wss://old.example"], &["https://old.example"]));
    f.store(
        &config(&["wss://new.example"], &["https://new.example"]),
        NOW + 1,
    );
    f.look(NOW + 2, std::time::Instant::now()).await;
    assert_eq!(
        *f.nostr.borrow(),
        urls(&["wss://new.example", "wss://old.example"])
    );

    f.main
        .device
        .db()
        .write(|tx| {
            store::end_relay(
                tx,
                crate::sync::servers_grace::RelayKind::Nostr,
                "wss://old.example",
            )
        })
        .expect("end the Nostr-Relay");
    f.look(NOW + 3, std::time::Instant::now()).await;

    assert_eq!(*f.nostr.borrow(), urls(&["wss://new.example"]));
    let map = hosts(f.last_map());
    assert!(
        map.len() == 1 && map[0].starts_with("https://old.example"),
        "the iroh relay stays: {map:?}"
    );
}
