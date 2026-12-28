//! The new device's pause and continue over real endpoints (spec 106, FR-010 to FR-013): a break
//! keeps the vault and shows the link as paused, the loop dials the main device again on its own,
//! and a main device that refuses, or is not there, is told apart.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::endpoint::presets;
use iroh::{Endpoint, RelayMode, SecretKey};

use super::*;
use crate::sync::link::host::resume_support::{
    broken_at, config, joiner_dir, joiner_parts, joiner_record, joiner_sizes, joiner_vault, serve,
    several_groups, thread_sizes,
};
use crate::sync::link::paused;
use crate::sync::link::status::{LinkFailure, LinkJoinState};

fn join_config() -> JoinConfig {
    JoinConfig {
        nostr_relays: Vec::new(),
        relay_mode: RelayMode::Disabled,
        bind_addr: config().bind_addr,
        search_timeout: Duration::from_secs(1),
        servers: None,
    }
}

#[test]
fn a_restarted_join_binds_with_the_servers_it_was_started_with() {
    let own = "https://relay.example".to_string();
    let chosen = crate::sync::servers::ServerConfig::only(
        vec!["wss://own.example".into()],
        vec![own.clone()],
    );

    let restored = join_config().with_stored(Some(chosen));

    assert_eq!(restored.nostr_relays, ["wss://own.example"]);
    let relays = restored.relay_mode.relay_map().urls::<Vec<RelayUrl>>();
    assert_eq!(relays, [own.parse::<RelayUrl>().expect("url")]);
    assert_eq!(restored.bind_addr, join_config().bind_addr);

    let old = join_config().with_stored(None);
    assert_eq!(
        old.relay_mode,
        RelayMode::Disabled,
        "an older record changes nothing"
    );
}

/// The new device's own endpoint, as the join binds it.
async fn endpoint_of(keys: &crate::sync::keys::DeviceKeys) -> Endpoint {
    let config = join_config();
    Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&keys.endpoint_secret))
        .relay_mode(config.relay_mode.clone())
        .clear_ip_transports()
        .bind_addr(config.bind_addr.expect("a loopback address"))
        .expect("an address")
        .bind()
        .await
        .expect("bind the new device's endpoint")
}

/// The states the join told the interface about, in order.
fn collector() -> (Emit, Arc<Mutex<Vec<LinkJoinState>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    (
        Arc::new(move |state: &LinkJoinState| sink.lock().expect("lock").push(state.clone())),
        seen,
    )
}

#[tokio::test]
async fn a_paused_join_continues_by_itself_when_the_main_device_is_there() {
    let (main, joiner) = several_groups();
    let served = serve(&main).await;
    let record = broken_at(
        &main,
        &joiner,
        postcard::to_allocvec(&served.node.addr()).expect("address"),
    )
    .await;
    let (replica, keys) = joiner_parts(&joiner);
    let endpoint = endpoint_of(&keys).await;
    let (emit, seen) = collector();

    let result = tokio::time::timeout(
        Duration::from_secs(60),
        continue_link(
            &LinkJoin::default(),
            &emit,
            &CancellationToken::new(),
            &replica,
            &keys,
            &join_config(),
            &endpoint,
            record,
        ),
    )
    .await
    .expect("the join ends");

    assert_eq!(result, Ok(()));
    assert_eq!(joiner_sizes(&joiner), thread_sizes(&main.device));
    assert_eq!(joiner_record(&joiner), None, "nothing is left to continue");
    let states = seen.lock().expect("lock").clone();
    assert!(
        matches!(
            states.first(),
            Some(LinkJoinState::Paused {
                reconnecting: false,
                ..
            })
        ),
        "the link shows as paused first: {states:?}"
    );
    assert!(
        states.iter().any(|s| matches!(
            s,
            LinkJoinState::Paused {
                reconnecting: true,
                ..
            }
        )),
        "and as reconnecting while a try runs: {states:?}"
    );
    assert!(
        states
            .iter()
            .any(|s| matches!(s, LinkJoinState::Transferring { .. })),
        "and as transferring once it goes on: {states:?}"
    );
}

#[tokio::test]
async fn a_main_device_that_refuses_three_times_ends_the_link() {
    let (main, joiner) = several_groups();
    let served = serve(&main).await;
    let record = broken_at(
        &main,
        &joiner,
        postcard::to_allocvec(&served.node.addr()).expect("address"),
    )
    .await;
    // The person on the main device gave the link up: its record is gone.
    paused::cancel(&main.device.replica, &record.link_id).expect("cancel");
    let (replica, keys) = joiner_parts(&joiner);
    let endpoint = endpoint_of(&keys).await;
    let (emit, _seen) = collector();
    let join = LinkJoin::default();
    let cancel = CancellationToken::new();
    // Do not wait out the seconds between the tries.
    let hurry = {
        let join = join.clone();
        let cancel = cancel.clone();
        tokio::spawn(async move {
            while !cancel.is_cancelled() {
                tokio::time::sleep(Duration::from_millis(300)).await;
                join.resume_now();
            }
        })
    };

    let result = tokio::time::timeout(
        Duration::from_secs(60),
        continue_link(
            &join,
            &emit,
            &cancel,
            &replica,
            &keys,
            &join_config(),
            &endpoint,
            record,
        ),
    )
    .await
    .expect("the join ends");
    cancel.cancel();
    hurry.abort();

    assert_eq!(result, Err(LinkFailure::CannotContinue));
    let stored = joiner_record(&joiner).expect("the record is still there");
    assert_eq!(stored.refusals, 3);
}

#[tokio::test]
async fn a_main_device_that_is_not_there_is_a_pause_and_not_an_end() {
    let (main, joiner) = several_groups();
    let served = serve(&main).await;
    let addr = postcard::to_allocvec(&served.node.addr()).expect("address");
    let record = broken_at(&main, &joiner, addr).await;
    // Nobody answers on that address any more.
    drop(served);
    let (replica, keys) = joiner_parts(&joiner);
    let endpoint = endpoint_of(&keys).await;
    let (emit, seen) = collector();
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let cancelling = async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        stop.cancel();
    };

    let (join, config) = (LinkJoin::default(), join_config());
    let (result, ()) = tokio::join!(
        continue_link(&join, &emit, &cancel, &replica, &keys, &config, &endpoint, record),
        cancelling
    );

    // Cancelling ends it; nothing before did.
    assert_eq!(result, Err(LinkFailure::ConnectionLost));
    let states = seen.lock().expect("lock").clone();
    assert!(
        states
            .iter()
            .all(|s| matches!(s, LinkJoinState::Paused { .. })),
        "{states:?}"
    );
    assert!(
        joiner_record(&joiner).is_some(),
        "the vault keeps what it stored"
    );
}

#[tokio::test]
async fn the_paused_state_shows_where_the_link_stopped() {
    let (main, joiner) = several_groups();
    let record = broken_at(&main, &joiner, Vec::new()).await;
    let (replica, keys) = joiner_parts(&joiner);
    let endpoint = endpoint_of(&keys).await;
    let (emit, seen) = collector();
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let cancelling = async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        stop.cancel();
    };

    let (join, config) = (LinkJoin::default(), join_config());
    let (_, ()) = tokio::join!(
        continue_link(
            &join,
            &emit,
            &cancel,
            &replica,
            &keys,
            &config,
            &endpoint,
            record.clone()
        ),
        cancelling
    );

    let states = seen.lock().expect("lock").clone();
    match states.first() {
        Some(LinkJoinState::Paused {
            progress,
            remote_id,
            ..
        }) => {
            assert_eq!(progress.total, record.total);
            assert_eq!(progress.done, record.done);
            assert_eq!(*remote_id, crate::sync::keys::hex(&record.host_endpoint));
        }
        other => panic!("{other:?}"),
    }
}

/// FR-015: a link that was paused when the app closed goes on when the vault is opened again: the
/// loop dials the main device and the vault ends as one that was linked without a break.
#[tokio::test]
async fn a_vault_paused_before_the_app_closed_continues_when_the_app_is_back() {
    let (main, joiner) = several_groups();
    let served = serve(&main).await;
    let record = broken_at(
        &main,
        &joiner,
        postcard::to_allocvec(&served.node.addr()).expect("address"),
    )
    .await;
    let vault = joiner_vault(&joiner, "anna");
    vault
        .mark_paused(record.started_at)
        .expect("pause the vault");
    let (emit, seen) = collector();
    let (join, config) = (LinkJoin::default(), join_config());
    let cancel = CancellationToken::new();

    let outcome = tokio::time::timeout(
        Duration::from_secs(60),
        drive_resume(&join, &emit, &cancel, &vault, &config, record),
    )
    .await
    .expect("the join ends");

    assert_eq!(outcome.0, Ok(()));
    assert_eq!(joiner_sizes(&joiner), thread_sizes(&main.device));
    assert_eq!(joiner_record(&joiner), None);
    let (done, cancel) = (Arc::new(Notify::new()), CancellationToken::new());
    join.conclude_with(&emit, cancel, done, vault, outcome.0, outcome.1);
    let states = seen.lock().expect("lock").clone();
    assert!(
        matches!(states.last(), Some(LinkJoinState::Done { vault_name }) if vault_name == "anna"),
        "{states:?}"
    );
    assert!(
        !joiner_dir(&joiner).join("vault.db.paused").exists(),
        "the paused marker went with the link"
    );
}

/// SC-006: a link that is given up while it waits to go on leaves no vault and no marker behind.
#[tokio::test]
async fn giving_up_a_paused_link_removes_the_vault_and_its_markers() {
    let (main, joiner) = several_groups();
    let record = broken_at(&main, &joiner, Vec::new()).await;
    let vault = joiner_vault(&joiner, "anna");
    vault
        .mark_paused(record.started_at)
        .expect("pause the vault");
    let marker = joiner_dir(&joiner).join("vault.db.paused");
    assert!(marker.exists(), "the vault is marked while the link waits");
    let (emit, seen) = collector();
    let (join, config) = (LinkJoin::default(), join_config());
    let cancel = CancellationToken::new();
    let cancel_when_paused = async {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if seen.lock().expect("lock").iter().any(|state| {
                    matches!(
                        state,
                        LinkJoinState::Paused {
                            reconnecting: false,
                            ..
                        }
                    )
                }) {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("resume reached the paused state before cancellation");
        cancel.cancel();
    };

    let (outcome, ()) = tokio::join!(
        drive_resume(&join, &emit, &cancel, &vault, &config, record),
        cancel_when_paused
    );
    assert_eq!(outcome.0, Err(LinkFailure::ConnectionLost));
    join.conclude_with(
        &emit,
        cancel,
        Arc::new(Notify::new()),
        vault,
        outcome.0,
        outcome.1,
    );

    assert!(!marker.exists(), "the paused marker went with the vault");
    #[cfg(not(windows))]
    assert!(
        !joiner_dir(&joiner).exists(),
        "the folder of the vault is gone"
    );
    #[cfg(windows)]
    assert!(
        !joiner_dir(&joiner).join("vault.db").exists(),
        "the database file is gone even if Windows keeps the directory"
    );
    let states = seen.lock().expect("lock").clone();
    assert!(
        matches!(states.last(), Some(LinkJoinState::Failed { .. })),
        "{states:?}"
    );
}
