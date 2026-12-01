//! Applies the server lists to the running session (spec 105, research R7).
//!
//! The lists are vault preferences, so a change can come from this device's settings or from
//! another device by sync. Either way the endpoint's iroh-Relays and the presence client's
//! Nostr-Relays must follow at once, not at the next restart. This is the one place that does it.

use std::sync::Arc;

use tokio::sync::{watch, Mutex, Notify};

use iroh::{RelayMode, RelayUrl};

use crate::sync::endpoint::SyncNode;
use crate::sync::replica::Replica;
use crate::sync::servers::{self, parse_relay_urls, relay_mode_for};
use crate::sync::servers_grace::{relay_plan, RelayPlan};

/// What the follower moves on the endpoint; a trait so the decision logic is tested without one.
pub(crate) trait IrohRelays {
    fn apply(&self, mode: &RelayMode) -> impl std::future::Future<Output = ()> + Send;
    fn set_dial_relays(&self, relays: Vec<RelayUrl>);
}

impl IrohRelays for SyncNode {
    async fn apply(&self, mode: &RelayMode) {
        self.apply_relays(mode).await;
    }

    fn set_dial_relays(&self, relays: Vec<RelayUrl>) {
        SyncNode::set_dial_relays(self, relays);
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

/// Keeps the session on the relays the lists name.
pub struct ServersFollower {
    replica: Arc<Replica>,
    nostr: watch::Sender<Vec<String>>,
    last: Mutex<Option<RelayPlan>>,
    wake: Arc<Notify>,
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
        }
    }

    /// Reads the lists and applies them now. A failure is logged, never returned: a relay that
    /// cannot be reached never blocks local work (Constitution VII).
    pub async fn apply_now(&self, node: &SyncNode) {
        let mut last = self.last.lock().await;
        let config = match crate::storage::query::read(self.replica.db(), |r| servers::read(r)) {
            Ok(config) => config,
            Err(error) => {
                log::warn!("sync: the server lists could not be read, keeping the relays: {error}");
                return;
            }
        };
        let plan = relay_plan(&config);
        apply_plan(&plan, &mut last, node, &self.nostr).await;
    }

    /// Applies the lists now and again whenever woken, until the session ends.
    pub async fn run(&self, node: &SyncNode) {
        loop {
            self.apply_now(node).await;
            self.wake.notified().await;
        }
    }
}

#[cfg(test)]
#[path = "servers_follow_tests.rs"]
mod tests;
