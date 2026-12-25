//! Refusals held while the store cannot be written (FR-018; contracts/protocol.md, "Results"): a
//! command whose transaction cannot commit is refused `storeUnavailable`, but its result and log
//! row wait in memory until the tick's probe commits. At most `MAX_HELD_RESULTS` are held, each
//! `(sender, nonce)` once; a restart loses them.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::log::{self, LogOutcome};
use super::results::{self, Answer};
use super::store::{Store, StoreError};
use crate::agent_host::protocol::envelope::{MessageType, Outcome, Reason};
use crate::agent_host::protocol::limits::MAX_HELD_RESULTS;
use crate::agent_host::protocol::seal::{PeerKey, Seal};

/// A command that could not be answered because the store could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldRefusal {
    pub sender: PeerKey,
    pub session: Option<String>,
    pub kind: MessageType,
    pub nonce: String,
    /// When the command arrived: the time of its log row.
    pub at: i64,
}

#[derive(Default)]
pub struct Held {
    refusals: Mutex<VecDeque<HeldRefusal>>,
}

impl Held {
    // Not `crate::locks`: agent_host/host imports nothing of the app (ADR 0033).
    #[allow(clippy::disallowed_methods)]
    fn refusals(&self) -> MutexGuard<'_, VecDeque<HeldRefusal>> {
        self.refusals.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Holds the refusal of a command; `false` when `MAX_HELD_RESULTS` are held already. A
    /// `(sender, nonce)` that is held already stays held once.
    pub fn hold(&self, refusal: HeldRefusal) -> bool {
        let mut refusals = self.refusals();
        if refusals
            .iter()
            .any(|held| held.sender == refusal.sender && held.nonce == refusal.nonce)
        {
            return true;
        }
        if refusals.len() >= MAX_HELD_RESULTS {
            return false;
        }
        refusals.push_back(refusal);
        true
    }

    /// Appends the result and log row of every held refusal, oldest first, each in its own
    /// transaction; how many. The first that the store still cannot write stays held with the
    /// rest, and its error is returned.
    pub fn append(&self, store: &Store, seal: &dyn Seal, now: i64) -> Result<usize, StoreError> {
        let mut refusals = self.refusals();
        let mut appended = 0;
        while let Some(held) = refusals.front() {
            let written = store.transaction(|tx| {
                let reason = Some(Reason::StoreUnavailable);
                let answer = Answer {
                    of: &held.nonce,
                    outcome: Outcome::Refused,
                    reason,
                    data: None,
                };
                results::append(tx, seal, &held.sender, held.kind.as_str(), answer, now)?;
                let session = held.session.as_deref();
                let kind = held.kind.as_str();
                log::record(
                    tx,
                    held.at,
                    &held.sender,
                    session,
                    kind,
                    LogOutcome::Refused,
                    reason,
                )?;
                Ok(())
            });
            match written {
                Ok(()) => appended += 1,
                Err(error) if error.is_unavailable() => return Err(error),
                Err(error) => {
                    ::log::error!("agent host: a held refusal could not be appended: {error}");
                }
            }
            refusals.pop_front();
        }
        Ok(appended)
    }
}
