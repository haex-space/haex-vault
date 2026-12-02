//! Applies the server lists to the running session (spec 105, research R7).
//!
//! The lists are vault preferences, so a change can come from this device's settings or from
//! another device by sync. Either way the endpoint's iroh-Relays and the presence client's
//! Nostr-Relays must follow at once, not at the next restart. This is the one place that does it,
//! and the one place that keeps the grace period of removed relays: it decides which relays the
//! device runs on, tells the other devices what it applied (the marker) and clears the record
//! when the period is over.

use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use tokio::sync::{watch, Mutex, Notify};

use iroh::{RelayMode, RelayUrl};

use crate::sync::endpoint::SyncNode;
use crate::sync::replica::Replica;
use crate::sync::servers::{self, parse_relay_urls, relay_mode_for, ServerConfig};
use crate::sync::servers_grace::{
    config_hash, is_restricted, relay_plan, Grace, PlanInputs, RelayPlan,
};
use crate::sync::servers_grace_store as store;
use crate::sync::servers_home::HomeWatch;

/// How often the follower looks again with nothing else asking: the grace period ends by date.
const TICK: Duration = Duration::from_secs(60 * 60);

/// What the follower moves on the endpoint; a trait so the decision logic is tested without one.
pub(crate) trait IrohRelays {
    fn apply(&self, mode: &RelayMode) -> impl std::future::Future<Output = ()> + Send;
    fn set_dial_relays(&self, relays: Vec<RelayUrl>);
    /// The relay the endpoint is connected to as its home relay, if any.
    fn home_relay(&self) -> Option<RelayUrl>;
    /// This device's own key: its marker, and the one device that is no peer.
    fn device_pubkey(&self) -> [u8; 32];
}

impl IrohRelays for SyncNode {
    async fn apply(&self, mode: &RelayMode) {
        self.apply_relays(mode).await;
    }

    fn set_dial_relays(&self, relays: Vec<RelayUrl>) {
        SyncNode::set_dial_relays(self, relays);
    }

    fn home_relay(&self) -> Option<RelayUrl> {
        SyncNode::home_relay(self)
    }

    fn device_pubkey(&self) -> [u8; 32] {
        SyncNode::device_pubkey(self)
    }
}

/// Applies `plan` unless it is the one applied last: the endpoint takes the relay set, presence is
/// told the Nostr-Relays when they changed.
pub(crate) async fn apply_plan(
    plan: &RelayPlan,
    last: &mut Option<RelayPlan>,
    iroh: &impl IrohRelays,
    nostr: &watch::Sender<Vec<String>>,
) {
    if last.as_ref() == Some(plan) {
        return;
    }
    iroh.apply(&relay_mode_for(&plan.iroh_map)).await;
    iroh.set_dial_relays(parse_relay_urls(&plan.iroh_dial));
    nostr.send_if_modified(|current| {
        if *current == plan.nostr {
            return false;
        }
        current.clone_from(&plan.nostr);
        true
    });
    *last = Some(plan.clone());
}

/// The clock of one look at the lists; injected so tests need no waiting.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Clock {
    pub now_ms: u64,
    pub now: Instant,
}

impl Clock {
    pub(crate) fn system() -> Self {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0);
        Self {
            now_ms,
            now: Instant::now(),
        }
    }
}

/// What one look at the vault found.
struct Look {
    config: ServerConfig,
    grace: Option<Grace>,
    all_applied: bool,
    /// The device list names a device besides this one.
    has_others: bool,
}

/// Keeps the session on the relays the lists name.
pub struct ServersFollower {
    replica: Arc<Replica>,
    nostr: watch::Sender<Vec<String>>,
    last: Mutex<Option<RelayPlan>>,
    wake: Arc<Notify>,
    home: StdMutex<HomeWatch>,
}

impl ServersFollower {
    /// `nostr` is the channel the presence loop listens on; `wake` is what asks for a new look at
    /// the lists, shared with whoever learns that they changed.
    pub fn new(
        replica: Arc<Replica>,
        nostr: watch::Sender<Vec<String>>,
        wake: Arc<Notify>,
    ) -> Self {
        Self {
            replica,
            nostr,
            last: Mutex::new(None),
            wake,
            home: StdMutex::new(HomeWatch::default()),
        }
    }

    /// Reads the lists and applies them now. A failure is logged, never returned: a relay that
    /// cannot be reached never blocks local work (Constitution VII).
    pub async fn apply_now(&self, node: &SyncNode) {
        self.apply_with(node, Clock::system()).await;
    }

    /// One look: reads the lists, the record and the markers, applies the plan, writes this
    /// device's marker and clears a record that is over.
    pub(crate) async fn apply_with(&self, iroh: &impl IrohRelays, clock: Clock) {
        let mut last = self.last.lock().await;
        let own = iroh.device_pubkey();
        let look = match self.look(&own) {
            Ok(look) => look,
            Err(error) => {
                log::warn!("sync: the server lists could not be read, keeping the relays: {error}");
                return;
            }
        };
        let mut inputs = PlanInputs {
            grace: look.grace.as_ref(),
            all_applied: look.all_applied,
            home_missing: false,
            now_ms: clock.now_ms,
        };
        let limited = is_restricted(&look.config, inputs);
        let old = look
            .grace
            .as_ref()
            .filter(|_| limited)
            .map(|grace| parse_relay_urls(&grace.iroh))
            .unwrap_or_default();
        inputs.home_missing = self.home.lock().unwrap_or_else(|e| e.into_inner()).update(
            clock.now,
            limited,
            &old,
            iroh.home_relay().as_ref(),
        );
        let plan = relay_plan(&look.config, inputs);
        apply_plan(&plan, &mut last, iroh, &self.nostr).await;
        drop(last);
        let live = look
            .grace
            .as_ref()
            .is_some_and(|grace| grace.is_live(&look.config, clock.now_ms, look.all_applied));
        self.settle(own, &look, live).await;
    }

    fn look(&self, own: &[u8; 32]) -> haex_crdt::Result<Look> {
        crate::storage::query::read(self.replica.db(), |r| {
            let config = servers::read(r)?;
            let grace = store::read_grace(r)?;
            let (all_applied, has_others) = store::applied_by_others(r, &config, own)?;
            Ok(Look {
                config,
                grace,
                all_applied,
                has_others,
            })
        })
    }

    /// Tells the other devices what this one runs on, and clears a record that is over. Failures
    /// are logged: the lists were applied either way.
    async fn settle(&self, own: [u8; 32], look: &Look, live: bool) {
        let marker = look.has_others.then(|| config_hash(&look.config));
        let ended = look.grace.clone().filter(|_| !live);
        if marker.is_none() && ended.is_none() {
            return;
        }
        let Ok(held) = self.replica.hold() else {
            return;
        };
        let replica = Arc::clone(&self.replica);
        let result = tokio::task::spawn_blocking(move || {
            let _held = held;
            replica.db().write(|tx| {
                if let Some(hash) = &marker {
                    store::write_marker(tx, &own, hash)?;
                }
                // Only the record that was read: a change made meanwhile is not ours to clear.
                if let Some(ended) = &ended {
                    if store::read_grace(tx)?.as_ref() == Some(ended) {
                        store::clear_grace(tx)?;
                    }
                }
                Ok(())
            })
        })
        .await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => log::warn!("sync: the applied marker could not be stored: {error}"),
            Err(error) => log::warn!("sync: the applied marker was not stored: {error}"),
        }
    }

    /// How long until the next look with nothing asking: a short poll while the endpoint is
    /// limited to removed relays (its home relay changes without a wake), else the tick that ends a
    /// grace period by date.
    fn wait(&self, now: Instant) -> Duration {
        self.home
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending(now)
            .map_or(TICK, |left| left.clamp(Duration::from_secs(1), TICK))
    }

    /// Applies the lists now and again whenever woken, until the session ends.
    pub async fn run(&self, node: &SyncNode) {
        loop {
            self.apply_now(node).await;
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep(self.wait(Instant::now())) => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "servers_follow_tests.rs"]
mod tests;
