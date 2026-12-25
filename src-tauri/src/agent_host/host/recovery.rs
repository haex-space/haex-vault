//! What the host does when it opens its store (FR-014, data-model.md, "Session"): no agent of an
//! earlier run is reattached in this spec, so every session that had not ended ends `error`,
//! `hostRestarted`, its open requests close with `hostRestarted`, every `output` still waiting for
//! its upload is refused `hostRestarted`, and every other command still `accepted-pending` becomes
//! `delivery-uncertain` and is never delivered again. One transaction: a host that dies during
//! recovery recovers again from the same state.
//!
//! While the host runs, a session whose agent was stopped because the store could not be written
//! ends `error`, `storeUnavailable` once the tick's probe commits (FR-018, data-model.md).

use super::log::{self, LogOutcome};
use super::results::{self, Answer};
use super::sessions::{EndCleanup, HeldSettlement, Sessions};
use super::store::StoreError;
use crate::agent_host::protocol::envelope::{Outcome, Reason};

/// What a recovery changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Recovered {
    pub sessions: usize,
    pub uncertain_commands: usize,
    pub refused_outputs: usize,
}

impl Sessions {
    /// Ends what an earlier run of the host left open. Run before the host takes commands.
    pub fn recover(&self) -> Result<Recovered, StoreError> {
        let now = self.now();
        let recovered = self.store().transaction(|tx| {
            // First the waiting fetches, which get a result; the rest has none to get.
            let waiting = log::pending_outputs(tx)?;
            for (id, sender, nonce) in &waiting {
                let answer = Answer {
                    of: nonce,
                    outcome: Outcome::Refused,
                    reason: Some(Reason::HostRestarted),
                    data: None,
                };
                results::append(tx, self.seal(), sender, "output", answer, now)?;
                log::settle_with(tx, *id, LogOutcome::Refused, Some(Reason::HostRestarted))?;
            }
            let uncertain_commands = log::settle_all_pending(tx)?;
            let ids = tx.unfinished_sessions()?;
            for id in &ids {
                self.end_in(
                    tx,
                    id,
                    "error",
                    Some("hostRestarted"),
                    EndCleanup {
                        closed_reason: "hostRestarted",
                        jobs: &[],
                        now,
                    },
                )?;
            }
            Ok(Recovered {
                sessions: ids.len(),
                uncertain_commands,
                refused_outputs: waiting.len(),
            })
        })?;
        if recovered.sessions > 0 || recovered.refused_outputs > 0 {
            self.wake();
        }
        Ok(recovered)
    }

    /// Holds the error transition of a session whose write failed until [`Self::retry_held`].
    pub(crate) fn hold_error(&self, id: &str) {
        let mut held = self.held_errors();
        if !held.iter().any(|held| held == id) {
            held.push(id.to_owned());
        }
    }

    /// Keeps settlements of session `id` until [`Self::retry_held`] could write them.
    pub(crate) fn hold_settlements(
        &self,
        id: &str,
        settlements: impl IntoIterator<Item = HeldSettlement>,
    ) {
        // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
        #[allow(clippy::disallowed_methods)]
        self.held_settlements
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(id.to_owned())
            .or_default()
            .extend(settlements);
    }

    /// Writes every held settlement, then ends every held session `error`, `storeUnavailable`,
    /// oldest first, each in its own transaction; how many sessions ended. Run by the tick after
    /// its probe committed. The first that the store still cannot write stays held with the rest,
    /// and its error is returned.
    pub fn retry_held(&self) -> Result<usize, StoreError> {
        // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
        #[allow(clippy::disallowed_methods)]
        let pending = self
            .held_settlements
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut settled = false;
        let now = self.now();
        for (id, held) in pending {
            match self.store().transaction(|tx| {
                for settlement in &held {
                    self.settle_held_in(tx, &id, settlement, now)?;
                }
                Ok(())
            }) {
                Ok(()) => {
                    // A worker may have held another one while this was written.
                    // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
                    #[allow(clippy::disallowed_methods)]
                    let mut all = self
                        .held_settlements
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(left) = all.get_mut(&id) {
                        left.drain(..held.len());
                        if left.is_empty() {
                            all.remove(&id);
                        }
                    }
                    settled = true;
                }
                Err(error) if error.is_unavailable() => return Err(error),
                Err(error) => ::log::error!(
                    "agent host: session {id}: held command outcomes could not be settled: {error}"
                ),
            }
        }
        let ids = self.held_errors().clone();
        let mut ended = 0;
        let mut failed = None;
        for id in ids {
            let jobs = self.queues().detach(&id);
            let reason = Some("storeUnavailable");
            match self.store().transaction(|tx| {
                self.end_in(
                    tx,
                    &id,
                    "error",
                    reason,
                    EndCleanup {
                        closed_reason: "sessionEnded",
                        jobs: &jobs,
                        now,
                    },
                )
            }) {
                Ok(()) => {
                    self.queues().finish_detach(&id);
                    ended += 1;
                }
                Err(error) if error.is_unavailable() => {
                    failed = Some(error);
                    break;
                }
                Err(error) => ::log::error!("agent host: session {id} could not end: {error}"),
            }
            self.held_errors().retain(|held| held != &id);
        }
        if ended > 0 || settled {
            self.wake();
        }
        failed.map_or(Ok(ended), Err)
    }
}
