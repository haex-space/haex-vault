//! What the host does when it opens its store (FR-014, data-model.md, "Session"): no agent of an
//! earlier run is reattached in this spec, so every session that had not ended ends `error`,
//! `hostRestarted`, its open requests close with `hostRestarted`, every `output` still waiting for
//! its upload is refused `hostRestarted`, and every other command still `accepted-pending` becomes
//! `delivery-uncertain` and is never delivered again. One transaction: a host that dies during
//! recovery recovers again from the same state.

use super::log::{self, LogOutcome};
use super::results::{self, Answer};
use super::sessions::Sessions;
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
                self.end_in(tx, id, "error", Some("hostRestarted"), "hostRestarted", now)?;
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
}
