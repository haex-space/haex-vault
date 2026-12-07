//! The outbox publisher (research R10, constitution VII): what the host wants to say is stored first
//! and handed to the relay from here, so neither the agent nor the store waits for the relay. A
//! message the relay refuses stays and is tried again with a growing pause; one whose envelope has
//! expired is dropped unsent, because the controller gets that event with `history` instead and
//! the host never republishes an expired envelope as current.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::store::{OutboxRow, Store, StoreError};
use crate::agent_host::protocol::clock::Clock;
use crate::agent_host::protocol::relay::Relay;

/// How many due rows one pass takes from the store.
const BATCH: u32 = 64;
/// The pause after the first failure; it doubles with every further one.
const FIRST_BACKOFF_MS: i64 = 1_000;
/// The longest pause between two tries.
const MAX_BACKOFF_MS: i64 = 5 * 60 * 1_000;

/// The pause before try number `attempts + 1` of a message that failed `attempts` times.
pub fn backoff_ms(attempts: u32) -> i64 {
    let doubled = FIRST_BACKOFF_MS.saturating_mul(1_i64 << attempts.min(20));
    doubled.min(MAX_BACKOFF_MS)
}

/// What one pass did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pass {
    /// Taken by the relay and removed.
    pub published: usize,
    /// Refused by the relay and kept for later.
    pub retried: usize,
    /// Expired and removed unsent.
    pub expired: usize,
}

pub struct Outbox {
    store: Arc<Store>,
    relay: Arc<dyn Relay>,
    clock: Clock,
    wake: Arc<Notify>,
}

impl Outbox {
    pub fn new(store: Arc<Store>, relay: Arc<dyn Relay>, clock: Clock, wake: Arc<Notify>) -> Self {
        Self {
            store,
            relay,
            clock,
            wake,
        }
    }

    /// Hands every due message to the relay, once. At the first refusal the rest of the batch is
    /// put off with the same pause, so a relay that is down is not asked again and again.
    pub async fn pass(&self) -> Result<Pass, StoreError> {
        let mut pass = Pass::default();
        loop {
            let now = (self.clock)();
            let due = self.store.outbox_due(now, BATCH)?;
            if due.is_empty() {
                return Ok(pass);
            }
            let mut failed = false;
            for row in &due {
                let now = (self.clock)();
                if row.expires_at <= now {
                    self.store
                        .outbox_done(&row.session_id, row.seq, &row.recipient)?;
                    pass.expired += 1;
                    continue;
                }
                if failed {
                    self.put_off(row, now)?;
                    pass.retried += 1;
                } else if self
                    .relay
                    .publish(&row.recipient, row.sealed.clone())
                    .await
                    .is_ok()
                {
                    self.store
                        .outbox_done(&row.session_id, row.seq, &row.recipient)?;
                    pass.published += 1;
                } else {
                    self.put_off(row, (self.clock)())?;
                    pass.retried += 1;
                    failed = true;
                }
            }
            if failed {
                return Ok(pass);
            }
        }
    }

    fn put_off(&self, row: &OutboxRow, now: i64) -> Result<(), StoreError> {
        self.store.outbox_retry(
            &row.session_id,
            row.seq,
            &row.recipient,
            now.saturating_add(backoff_ms(row.attempts)),
        )
    }

    /// Runs passes until the task is aborted: after each one it waits for the next due time or for
    /// the sessions to say that there is something new.
    pub fn spawn(self: Arc<Self>) -> JoinHandle<()> {
        tokio::spawn(async move {
            loop {
                let pass_failed = if let Err(error) = self.pass().await {
                    ::log::error!("agent host: the outbox pass failed: {error}");
                    true
                } else {
                    false
                };
                if pass_failed {
                    tokio::time::sleep(Duration::from_millis(FIRST_BACKOFF_MS as u64)).await;
                    continue;
                }
                let wait = match self.store.outbox_next_try_at() {
                    Ok(Some(at)) => Some(u64::try_from(at - (self.clock)()).unwrap_or(0)),
                    Ok(None) => None,
                    Err(error) => {
                        ::log::error!("agent host: the outbox cannot be read: {error}");
                        Some(MAX_BACKOFF_MS as u64)
                    }
                };
                match wait {
                    Some(ms) => {
                        tokio::select! {
                            () = self.wake.notified() => {}
                            () = tokio::time::sleep(Duration::from_millis(ms)) => {}
                        }
                    }
                    None => self.wake.notified().await,
                }
            }
        })
    }
}

#[cfg(test)]
#[path = "outbox_tests.rs"]
mod tests;
