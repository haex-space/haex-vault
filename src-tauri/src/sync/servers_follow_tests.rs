use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::RelayMode;
use tokio::sync::watch;

use super::*;
use crate::sync::endpoint::{NodeConfig, SyncNode};
use crate::sync::servers;
use crate::sync::servers::ServerConfig;
use crate::sync::test_support::Member;

fn urls(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// Records what the follower asked the endpoint to run on.
#[derive(Default)]
struct Recorder {
    modes: Mutex<Vec<Vec<String>>>,
    dial: Mutex<Vec<Vec<String>>>,
}

impl IrohRelays for Recorder {
    async fn apply(&self, mode: &RelayMode) {
        let mut seen: Vec<String> = mode
            .relay_map()
            .urls::<Vec<iroh::RelayUrl>>()
            .iter()
            .map(ToString::to_string)
            .collect();
        seen.sort();
        self.modes.lock().unwrap().push(seen);
    }

    fn set_dial_relays(&self, relays: Vec<iroh::RelayUrl>) {
        self.dial
            .lock()
            .unwrap()
            .push(relays.iter().map(ToString::to_string).collect());
    }
}

fn config(nostr: &[&str], iroh: &[&str]) -> ServerConfig {
    ServerConfig::only(urls(nostr), urls(iroh))
}

#[tokio::test]
async fn new_lists_reach_the_endpoint_and_the_presence_client() {
    let recorder = Recorder::default();
    let (nostr, nostr_rx) = watch::channel(Vec::<String>::new());
    let mut last = None;
    let plan = relay_plan(&config(
        &["wss://relay.example.org"],
        &["https://iroh.example.org"],
    ));

    apply_plan(&plan, &mut last, &recorder, &nostr).await;

    assert_eq!(*nostr_rx.borrow(), urls(&["wss://relay.example.org"]));
    let modes = recorder.modes.lock().unwrap();
    assert_eq!(modes.len(), 1);
    assert!(
        modes[0]
            .iter()
            .any(|url| url.starts_with("https://iroh.example.org")),
        "the endpoint must run on the person's iroh server, got {:?}",
        modes[0]
    );
}

/// Spec 105 (research R1): the relays every dial names follow the list, built-in ones included.
#[tokio::test]
async fn the_dial_relays_follow_the_iroh_list() {
    let recorder = Recorder::default();
    let (nostr, _rx) = watch::channel(Vec::<String>::new());
    let mut last = None;
    let plan = relay_plan(&config(
        &[],
        &["https://iroh.example.org", "https://two.example.org"],
    ));

    apply_plan(&plan, &mut last, &recorder, &nostr).await;

    let dial = recorder.dial.lock().unwrap();
    assert_eq!(dial.len(), 1);
    assert_eq!(
        dial[0],
        vec![
            "https://iroh.example.org/".to_string(),
            "https://two.example.org/".to_string()
        ]
    );
}

#[tokio::test]
async fn an_unchanged_plan_does_nothing() {
    let recorder = Recorder::default();
    let (nostr, mut nostr_rx) = watch::channel(Vec::<String>::new());
    let mut last = None;
    let plan = relay_plan(&config(&["wss://relay.example.org"], &[]));

    apply_plan(&plan, &mut last, &recorder, &nostr).await;
    nostr_rx.borrow_and_update();
    apply_plan(&plan, &mut last, &recorder, &nostr).await;

    assert_eq!(
        recorder.modes.lock().unwrap().len(),
        1,
        "the endpoint is asked once"
    );
    assert!(!nostr_rx.has_changed().unwrap(), "presence is told once");
}

#[tokio::test]
async fn a_changed_plan_is_applied_again() {
    let recorder = Recorder::default();
    let (nostr, nostr_rx) = watch::channel(Vec::<String>::new());
    let mut last = None;
    apply_plan(
        &relay_plan(&config(&["wss://a.example"], &[])),
        &mut last,
        &recorder,
        &nostr,
    )
    .await;
    apply_plan(
        &relay_plan(&config(&["wss://b.example"], &[])),
        &mut last,
        &recorder,
        &nostr,
    )
    .await;

    assert_eq!(*nostr_rx.borrow(), urls(&["wss://b.example"]));
    assert_eq!(recorder.modes.lock().unwrap().len(), 2);
}

async fn bind(member: &Member) -> SyncNode {
    SyncNode::bind(
        Arc::clone(&member.device.replica),
        member.keys.clone(),
        member.vault,
        NodeConfig {
            relay_mode: RelayMode::Disabled,
            bind_addr: Some((Ipv4Addr::LOCALHOST, 0).into()),
            session: None,
        },
        Arc::new(|_| {}),
    )
    .await
    .expect("bind")
}

/// A list that reaches the vault's preferences (here written directly, as the sync engine does
/// when it applies a pull) and a wake of the follower: presence hears of the new Nostr-Relays
/// without a restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_list_written_to_the_vault_reaches_presence_when_the_follower_is_woken() {
    let member = Member::genesis();
    let node = Arc::new(bind(&member).await);
    let (nostr, mut nostr_rx) = watch::channel(Vec::<String>::new());
    let wake = Arc::new(tokio::sync::Notify::new());
    let follower = Arc::new(ServersFollower::new(
        Arc::clone(&member.device.replica),
        nostr,
        Arc::clone(&wake),
    ));
    let running = {
        let (follower, node) = (Arc::clone(&follower), Arc::clone(&node));
        tokio::spawn(async move { follower.run(&node).await })
    };

    // The first pass applies what the vault holds: the built-in servers.
    tokio::time::timeout(Duration::from_secs(5), nostr_rx.changed())
        .await
        .expect("the first pass tells presence the built-in servers")
        .expect("the channel stays open");
    nostr_rx.borrow_and_update();

    member
        .device
        .db()
        .write(|tx| {
            servers::write(
                tx,
                &ServerConfig::only(urls(&["wss://arrived.example.org"]), Vec::new()),
            )
        })
        .expect("store the lists");
    wake.notify_one();

    tokio::time::timeout(Duration::from_secs(5), nostr_rx.changed())
        .await
        .expect("a woken follower applies the new list")
        .expect("the channel stays open");
    assert_eq!(*nostr_rx.borrow(), urls(&["wss://arrived.example.org"]));

    running.abort();
    node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn apply_now_changes_nothing_when_the_lists_are_unchanged() {
    let member = Member::genesis();
    let node = bind(&member).await;
    let (nostr, mut nostr_rx) = watch::channel(Vec::<String>::new());
    let follower = ServersFollower::new(
        Arc::clone(&member.device.replica),
        nostr,
        Arc::new(tokio::sync::Notify::new()),
    );
    follower.apply_now(&node).await;
    nostr_rx.borrow_and_update();
    follower.apply_now(&node).await;
    assert!(!nostr_rx.has_changed().unwrap());
    node.shutdown().await;
}
