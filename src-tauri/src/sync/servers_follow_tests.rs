use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::RelayMode;
use tokio::sync::watch;

use super::*;
use crate::sync::endpoint::{NodeConfig, SyncNode};
use crate::sync::servers;
use crate::sync::servers::ServerConfig;
use crate::sync::servers_grace::config_hash;
use crate::sync::servers_grace_store::store_change;
use crate::sync::test_support::Member;

fn urls(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// Records what the follower asked the endpoint to run on.
#[derive(Default)]
struct Recorder {
    modes: Mutex<Vec<Vec<String>>>,
    dial: Mutex<Vec<Vec<String>>>,
    home: Mutex<Option<iroh::RelayUrl>>,
    own: [u8; 32],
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

    fn home_relay(&self) -> Option<iroh::RelayUrl> {
        self.home.lock().unwrap().clone()
    }

    fn device_pubkey(&self) -> [u8; 32] {
        self.own
    }
}

/// The plan for `config` with no grace record.
fn plan_of(config: &ServerConfig) -> RelayPlan {
    relay_plan(config, PlanInputs::default())
}

fn config(nostr: &[&str], iroh: &[&str]) -> ServerConfig {
    ServerConfig::only(urls(nostr), urls(iroh))
}

#[tokio::test]
async fn new_lists_reach_the_endpoint_and_the_presence_client() {
    let recorder = Recorder::default();
    let (nostr, nostr_rx) = watch::channel(Vec::<String>::new());
    let mut last = None;
    let plan = plan_of(&config(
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
    let plan = plan_of(&config(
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
    let plan = plan_of(&config(&["wss://relay.example.org"], &[]));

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
        &plan_of(&config(&["wss://a.example"], &[])),
        &mut last,
        &recorder,
        &nostr,
    )
    .await;
    apply_plan(
        &plan_of(&config(&["wss://b.example"], &[])),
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

// Spec 105, the grace period and the applied marker.

const NOW: u64 = 1_800_000_000_000;

/// A follower on a vault of two devices, with a recorder that stands in for the endpoint of
/// `main`.
struct Fixture {
    main: Member,
    other: Member,
    follower: ServersFollower,
    recorder: Recorder,
    nostr: watch::Receiver<Vec<String>>,
}

fn fixture() -> Fixture {
    let main = Member::genesis();
    let other = Member::join(&main);
    main.add(&other);
    let (nostr_tx, nostr) = watch::channel(Vec::<String>::new());
    let follower = ServersFollower::new(
        Arc::clone(&main.device.replica),
        nostr_tx,
        Arc::new(tokio::sync::Notify::new()),
    );
    let recorder = Recorder {
        own: main.keys.device_pubkey,
        ..Recorder::default()
    };
    Fixture {
        main,
        other,
        follower,
        recorder,
        nostr,
    }
}

impl Fixture {
    /// The lists `main` stood on before the change under test, stored without a record.
    fn seed(&self, config: &ServerConfig) {
        self.main
            .device
            .db()
            .write(|tx| servers::write(tx, config))
            .expect("seed the lists");
    }

    /// The person stores new lists on `main` at `now_ms`.
    fn store(&self, config: &ServerConfig, now_ms: u64) {
        let own = self.main.keys.device_pubkey;
        self.main
            .device
            .db()
            .write(|tx| store_change(tx, config, Some(&own), now_ms))
            .expect("store the lists");
    }

    async fn look(&self, now_ms: u64, now: std::time::Instant) {
        self.follower
            .apply_with(&self.recorder, Clock { now_ms, now })
            .await;
    }

    fn marker_of(&self, member: &Member) -> Option<String> {
        crate::storage::query::read(self.main.device.db(), |r| {
            crate::storage::preferences::get(
                r,
                crate::storage::preferences::PrefScope::Vault,
                &store::marker_key(&member.keys.device_pubkey),
            )
        })
        .expect("read the marker")
    }

    fn record(&self) -> Option<Grace> {
        crate::storage::query::read(self.main.device.db(), |r| store::read_grace(r))
            .expect("read the record")
    }

    /// `other` reports that it runs on the lists stored now.
    fn other_applies(&self) {
        let config = crate::storage::query::read(self.main.device.db(), |r| servers::read(r))
            .expect("read the lists");
        let key = self.other.keys.device_pubkey;
        let hash = config_hash(&config);
        self.main
            .device
            .db()
            .write(|tx| store::write_marker(tx, &key, &hash).map(|_| ()))
            .expect("write the marker");
    }

    fn last_map(&self) -> Vec<String> {
        self.recorder
            .modes
            .lock()
            .unwrap()
            .last()
            .cloned()
            .expect("the endpoint was asked")
    }
}

fn relay(url: &str) -> iroh::RelayUrl {
    url.parse().expect("relay url")
}

fn hosts(map: Vec<String>) -> Vec<String> {
    map.into_iter().filter(|url| !url.is_empty()).collect()
}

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
