//! The in-memory relay (tasks T012): store and forward, and each fault.

use std::time::Duration;

use super::*;
use crate::agent_host::testing::manual_clock::ManualClock;

const DAY: i64 = 24 * 60 * 60 * 1000;

fn key(n: u8) -> PeerKey {
    PeerKey([n; 32])
}

fn relay(seed: u64) -> (InMemoryRelay, ManualClock) {
    let clock = ManualClock::new(0);
    (InMemoryRelay::new(clock.clock(), seed), clock)
}

/// Lets the delivery tasks the relay spawned run.
async fn settle() {
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
}

fn drain(sub: &mut Subscription) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(d) = sub.try_next() {
        out.push(d.sealed);
    }
    out
}

fn msg(n: u8) -> Vec<u8> {
    vec![n]
}

#[tokio::test(start_paused = true)]
async fn a_message_is_stored_and_served_to_a_subscriber_that_comes_later() {
    let (relay, _clock) = relay(1);
    relay.publish(&key(2), msg(1)).await.expect("publish");
    relay.publish(&key(2), msg(2)).await.expect("publish");
    assert_eq!(relay.stored_len(), 2);
    let mut sub = relay.subscribe(&key(2), 0).await.expect("subscribe");
    assert_eq!(drain(&mut sub), vec![msg(1), msg(2)]);
}

#[tokio::test(start_paused = true)]
async fn a_live_subscriber_gets_only_what_is_addressed_to_it() {
    let (relay, _clock) = relay(1);
    let mut for_a = relay.subscribe(&key(1), 0).await.expect("subscribe");
    let mut for_b = relay.subscribe(&key(2), 0).await.expect("subscribe");
    relay.publish(&key(1), msg(7)).await.expect("publish");
    assert_eq!(drain(&mut for_a), vec![msg(7)]);
    assert!(drain(&mut for_b).is_empty());
    assert_eq!(relay.delivered_len(), 1);
}

#[tokio::test(start_paused = true)]
async fn since_hides_what_was_stored_before_it() {
    let (relay, clock) = relay(1);
    clock.set(1_000);
    relay.publish(&key(2), msg(1)).await.expect("publish");
    clock.set(2_000);
    relay.publish(&key(2), msg(2)).await.expect("publish");
    let mut sub = relay.subscribe(&key(2), 1_500).await.expect("subscribe");
    assert_eq!(drain(&mut sub), vec![msg(2)]);
    let mut at = relay.subscribe(&key(2), 2_000).await.expect("subscribe");
    assert_eq!(drain(&mut at), vec![msg(2)], "since is inclusive");
}

#[tokio::test(start_paused = true)]
async fn a_dropped_message_is_taken_and_then_lost_for_good() {
    let (relay, _clock) = relay(1);
    relay.set_faults(Faults {
        drop_per_mille: 1_000,
        ..Faults::default()
    });
    let mut live = relay.subscribe(&key(2), 0).await.expect("subscribe");
    assert!(
        relay.publish(&key(2), msg(1)).await.is_ok(),
        "the relay says yes"
    );
    assert!(drain(&mut live).is_empty());
    assert_eq!(relay.stored_len(), 0);
    let mut later = relay.subscribe(&key(2), 0).await.expect("subscribe");
    assert!(drain(&mut later).is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_same_seed_drops_the_same_messages() {
    async fn run(seed: u64) -> Vec<Vec<u8>> {
        let (relay, _clock) = relay(seed);
        relay.set_faults(Faults {
            drop_per_mille: 300,
            ..Faults::default()
        });
        let mut sub = relay.subscribe(&key(2), 0).await.expect("subscribe");
        for n in 0..200u8 {
            relay.publish(&key(2), msg(n)).await.expect("publish");
        }
        drain(&mut sub)
    }
    let first = run(5).await;
    assert_eq!(first, run(5).await);
    assert_ne!(first, run(6).await);
    assert!(
        (100..180).contains(&first.len()),
        "about 140 of 200 survive, got {}",
        first.len()
    );
}

#[tokio::test(start_paused = true)]
async fn a_duplicate_is_stored_and_delivered_twice() {
    let (relay, _clock) = relay(1);
    relay.set_faults(Faults {
        duplicate_per_mille: 1_000,
        ..Faults::default()
    });
    let mut live = relay.subscribe(&key(2), 0).await.expect("subscribe");
    relay.publish(&key(2), msg(1)).await.expect("publish");
    assert_eq!(drain(&mut live), vec![msg(1), msg(1)]);
    assert_eq!(relay.stored_len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_reorder_swaps_neighbours_live_and_leaves_the_stored_order_alone() {
    let (relay, _clock) = relay(1);
    relay.set_faults(Faults {
        reorder_per_mille: 1_000,
        ..Faults::default()
    });
    let mut live = relay.subscribe(&key(2), 0).await.expect("subscribe");
    for n in 1..=4u8 {
        relay.publish(&key(2), msg(n)).await.expect("publish");
    }
    assert_eq!(drain(&mut live), vec![msg(2), msg(1), msg(4), msg(3)]);
    let mut later = relay.subscribe(&key(2), 0).await.expect("subscribe");
    assert_eq!(drain(&mut later), vec![msg(1), msg(2), msg(3), msg(4)]);
}

#[tokio::test(start_paused = true)]
async fn the_message_a_reorder_holds_last_is_released_on_request() {
    let (relay, _clock) = relay(1);
    relay.set_faults(Faults {
        reorder_per_mille: 1_000,
        ..Faults::default()
    });
    let mut live = relay.subscribe(&key(2), 0).await.expect("subscribe");
    for n in 1..=3u8 {
        relay.publish(&key(2), msg(n)).await.expect("publish");
    }
    assert_eq!(drain(&mut live), vec![msg(2), msg(1)]);
    relay.release_held();
    assert_eq!(drain(&mut live), vec![msg(3)]);
}

#[tokio::test(start_paused = true)]
async fn a_delay_holds_a_live_delivery_until_the_time_has_passed() {
    let (relay, _clock) = relay(1);
    relay.set_faults(Faults {
        delay_ms: (100, 100),
        ..Faults::default()
    });
    let mut live = relay.subscribe(&key(2), 0).await.expect("subscribe");
    relay.publish(&key(2), msg(1)).await.expect("publish");
    settle().await;
    assert!(drain(&mut live).is_empty());
    tokio::time::advance(Duration::from_millis(99)).await;
    settle().await;
    assert!(drain(&mut live).is_empty());
    tokio::time::advance(Duration::from_millis(1)).await;
    settle().await;
    assert_eq!(drain(&mut live), vec![msg(1)]);
}

#[tokio::test(start_paused = true)]
async fn delayed_reorder_delivers_the_new_message_before_the_held_one() {
    let (relay, _clock) = relay(1);
    relay.set_faults(Faults {
        delay_ms: (100, 100),
        reorder_per_mille: 1_000,
        ..Faults::default()
    });
    let mut live = relay.subscribe(&key(2), 0).await.expect("subscribe");
    relay.publish(&key(2), msg(1)).await.expect("hold first");
    relay
        .publish(&key(2), msg(2))
        .await
        .expect("publish second");

    // The delay starts at publish time, even if the spawned task has not been polled yet.
    tokio::time::advance(Duration::from_millis(100)).await;
    settle().await;

    assert_eq!(drain(&mut live), vec![msg(2), msg(1)]);
}

#[tokio::test(start_paused = true)]
async fn an_offline_window_refuses_publishing_and_subscribing_and_then_ends() {
    let (relay, clock) = relay(1);
    relay.add_offline_window(1_000, 2_000);
    clock.set(999);
    assert!(relay.publish(&key(2), msg(1)).await.is_ok());
    clock.set(1_000);
    assert_eq!(
        relay.publish(&key(2), msg(2)).await,
        Err(RelayError::Offline)
    );
    assert!(matches!(
        relay.subscribe(&key(2), 0).await,
        Err(RelayError::Offline)
    ));
    clock.set(1_999);
    assert_eq!(
        relay.publish(&key(2), msg(3)).await,
        Err(RelayError::Offline)
    );
    clock.set(2_000);
    assert!(relay.publish(&key(2), msg(4)).await.is_ok());
    let mut sub = relay.subscribe(&key(2), 0).await.expect("back online");
    assert_eq!(
        drain(&mut sub),
        vec![msg(1), msg(4)],
        "what was refused was never stored"
    );
}

#[tokio::test(start_paused = true)]
async fn the_relay_forgets_what_it_stored_longer_ago_than_its_retention() {
    let (relay, clock) = relay(1);
    relay.set_faults(Faults {
        retention_ms: Some(1_000),
        ..Faults::default()
    });
    relay.publish(&key(2), msg(1)).await.expect("publish");
    clock.set(1_000);
    let mut within = relay.subscribe(&key(2), 0).await.expect("subscribe");
    assert_eq!(drain(&mut within), vec![msg(1)]);
    clock.set(1_001);
    let mut after = relay.subscribe(&key(2), 0).await.expect("subscribe");
    assert!(drain(&mut after).is_empty());
    assert_eq!(relay.stored_len(), 0);
}

#[tokio::test(start_paused = true)]
async fn the_relay_does_not_enforce_a_messages_expiry() {
    let (relay, clock) = relay(1);
    // The relay cannot read this; what it says about its own expiry is for the receiver.
    relay
        .publish(&key(2), br#"{"expiresAt":1}"#.to_vec())
        .await
        .expect("publish");
    clock.advance(100 * DAY);
    let mut sub = relay.subscribe(&key(2), 0).await.expect("subscribe");
    assert_eq!(drain(&mut sub), vec![br#"{"expiresAt":1}"#.to_vec()]);
}
