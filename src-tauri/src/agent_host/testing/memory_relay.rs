//! An in-memory relay with faults a test sets (FR-020): store and forward, a subscription since a
//! time, and delay, drop, duplicate, reorder, offline windows and a retention after which it
//! forgets. It reads nothing of what it carries, so it never enforces a message's expiry: the
//! host's own check is what is tested. Faults are drawn from a seeded generator.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::mpsc;

use super::rng::Rng;
use crate::agent_host::protocol::clock::Clock;
use crate::agent_host::protocol::relay::{Delivered, Relay, RelayError, Subscription};
use crate::agent_host::protocol::seal::PeerKey;

/// What goes wrong, per message. A probability is in thousandths.
#[derive(Debug, Clone, Default)]
pub(crate) struct Faults {
    /// A random delay in milliseconds of tokio time, from the first to the second number, before
    /// a live delivery. A range above zero also reorders.
    pub(crate) delay_ms: (u64, u64),
    /// The relay takes the message and never stores or delivers it.
    pub(crate) drop_per_mille: u32,
    /// The relay stores and delivers it twice.
    pub(crate) duplicate_per_mille: u32,
    /// A live delivery is held back until the next message has been delivered.
    pub(crate) reorder_per_mille: u32,
    /// The relay forgets what it stored longer ago than this.
    pub(crate) retention_ms: Option<i64>,
}

struct Stored {
    to: PeerKey,
    sealed: Vec<u8>,
    at_ms: i64,
}

struct State {
    stored: Vec<Stored>,
    subscribers: Vec<(PeerKey, mpsc::UnboundedSender<Delivered>)>,
    held: Option<(PeerKey, Vec<u8>)>,
    faults: Faults,
    offline: Vec<(i64, i64)>,
    rng: Rng,
    published: usize,
    delivered: usize,
}

impl State {
    fn is_offline(&self, now_ms: i64) -> bool {
        self.offline
            .iter()
            .any(|(from, to)| *from <= now_ms && now_ms < *to)
    }

    /// Forgets what is older than the retention.
    fn purge(&mut self, now_ms: i64) {
        if let Some(retention) = self.faults.retention_ms {
            self.stored.retain(|s| now_ms - s.at_ms <= retention);
        }
    }

    fn random_delay_ms(&mut self) -> u64 {
        let (low, high) = self.faults.delay_ms;
        if high > low {
            low + self.rng.below(high - low + 1)
        } else {
            low
        }
    }

    /// Which live deliveries a copy of a message causes now: itself, followed by the one a reorder
    /// fault was holding; or nothing, when a reorder fault holds it back.
    fn plan_live(&mut self, to: PeerKey, sealed: Vec<u8>) -> Vec<(PeerKey, Vec<u8>)> {
        let reorder = self.faults.reorder_per_mille;
        if self.held.is_none() && self.rng.chance_per_mille(reorder) {
            self.held = Some((to, sealed));
            return Vec::new();
        }
        let mut now = vec![(to, sealed)];
        now.extend(self.held.take());
        now
    }

    fn channels_for(&self, peer: &PeerKey) -> Vec<mpsc::UnboundedSender<Delivered>> {
        self.subscribers
            .iter()
            .filter(|(me, _)| me == peer)
            .map(|(_, tx)| tx.clone())
            .collect()
    }
}

/// A pending live delivery group: the messages in a reorder pair stay in order after the delay.
type Pending = (Vec<(mpsc::UnboundedSender<Delivered>, Vec<u8>)>, u64);

#[derive(Clone)]
pub(crate) struct InMemoryRelay {
    clock: Clock,
    state: Arc<Mutex<State>>,
}

impl InMemoryRelay {
    pub(crate) fn new(clock: Clock, seed: u64) -> Self {
        Self {
            clock,
            state: Arc::new(Mutex::new(State {
                stored: Vec::new(),
                subscribers: Vec::new(),
                held: None,
                faults: Faults::default(),
                offline: Vec::new(),
                rng: Rng::new(seed),
                published: 0,
                delivered: 0,
            })),
        }
    }

    pub(crate) fn set_faults(&self, faults: Faults) {
        self.state.lock().expect("relay state").faults = faults;
    }

    /// The relay cannot be reached from `from_ms` up to, not including, `to_ms` (the relay's
    /// clock): publishing and subscribing fail.
    pub(crate) fn add_offline_window(&self, from_ms: i64, to_ms: i64) {
        self.state
            .lock()
            .expect("relay state")
            .offline
            .push((from_ms, to_ms));
    }

    /// Delivers the message a reorder fault is still holding back.
    pub(crate) fn release_held(&self) {
        let pending = {
            let mut guard = self.state.lock().expect("relay state");
            let Some((to, sealed)) = guard.held.take() else {
                return;
            };
            let deliveries = guard
                .channels_for(&to)
                .into_iter()
                .map(|tx| (tx, sealed.clone()))
                .collect();
            vec![(deliveries, 0)]
        };
        self.dispatch(pending);
    }

    /// How many messages the relay has stored now.
    pub(crate) fn stored_len(&self) -> usize {
        self.state.lock().expect("relay state").stored.len()
    }

    /// How many live deliveries it has made.
    pub(crate) fn delivered_len(&self) -> usize {
        self.state.lock().expect("relay state").delivered
    }

    /// Sends now, or after the delay in tokio time, and counts what was delivered.
    fn dispatch(&self, pending: Vec<Pending>) {
        for (deliveries, delay_ms) in pending {
            let state = self.state.clone();
            let send = move || {
                for (tx, sealed) in deliveries {
                    if tx.send(Delivered { sealed }).is_ok() {
                        state.lock().expect("relay state").delivered += 1;
                    }
                }
            };
            if delay_ms == 0 {
                send();
            } else {
                let delay = tokio::time::sleep(Duration::from_millis(delay_ms));
                tokio::spawn(async move {
                    delay.await;
                    send();
                });
            }
        }
    }
}

#[async_trait]
impl Relay for InMemoryRelay {
    async fn publish(&self, to: &PeerKey, sealed: Vec<u8>) -> Result<(), RelayError> {
        let now = (self.clock)();
        let pending = {
            let mut guard = self.state.lock().expect("relay state");
            let state = &mut *guard;
            if state.is_offline(now) {
                return Err(RelayError::Offline);
            }
            state.published += 1;
            if state.rng.chance_per_mille(state.faults.drop_per_mille) {
                return Ok(());
            }
            state.purge(now);
            let copies = if state.rng.chance_per_mille(state.faults.duplicate_per_mille) {
                2
            } else {
                1
            };
            for _ in 0..copies {
                state.stored.push(Stored {
                    to: *to,
                    sealed: sealed.clone(),
                    at_ms: now,
                });
            }
            let mut pending = Vec::new();
            for _ in 0..copies {
                let planned = state.plan_live(*to, sealed.clone());
                if !planned.is_empty() {
                    let delay_ms = state.random_delay_ms();
                    let mut deliveries = Vec::new();
                    for (target, bytes) in planned {
                        for tx in state.channels_for(&target) {
                            deliveries.push((tx, bytes.clone()));
                        }
                    }
                    pending.push((deliveries, delay_ms));
                }
            }
            pending
        };
        self.dispatch(pending);
        Ok(())
    }

    async fn subscribe(&self, me: &PeerKey, since_ms: i64) -> Result<Subscription, RelayError> {
        let now = (self.clock)();
        let mut guard = self.state.lock().expect("relay state");
        let state = &mut *guard;
        if state.is_offline(now) {
            return Err(RelayError::Offline);
        }
        state.purge(now);
        let (tx, rx) = mpsc::unbounded_channel();
        for stored in state
            .stored
            .iter()
            .filter(|s| s.to == *me && s.at_ms >= since_ms)
        {
            let _ = tx.send(Delivered {
                sealed: stored.sealed.clone(),
            });
        }
        state.subscribers.push((*me, tx));
        Ok(Subscription::new(rx))
    }
}

#[cfg(test)]
#[path = "memory_relay_tests.rs"]
mod tests;
