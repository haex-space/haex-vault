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

#[path = "servers_follow_grace_records_tests.rs"]
mod grace_records;
#[path = "servers_follow_plan_following_tests.rs"]
mod plan_following;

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
