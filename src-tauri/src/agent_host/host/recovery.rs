//! What the host does when it opens its store (FR-014, data-model.md, "Session"): no agent of an
//! earlier run is reattached in this spec, so every session that had not ended ends `error`,
//! `hostRestarted`, its open requests close with `hostRestarted`, and every command still
//! `accepted-pending` becomes `delivery-uncertain` and is never delivered again. One transaction:
//! a host that dies during recovery recovers again from the same state.

use super::log;
use super::sessions::Sessions;
use super::store::StoreError;

/// What a recovery changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Recovered {
    pub sessions: usize,
    pub uncertain_commands: usize,
}

impl Sessions {
    /// Ends what an earlier run of the host left open. Run before the host takes commands.
    pub fn recover(&self) -> Result<Recovered, StoreError> {
        let now = self.now();
        let recovered = self.store().transaction(|tx| {
            let uncertain_commands = log::settle_all_pending(tx)?;
            let ids = tx.unfinished_sessions()?;
            for id in &ids {
                self.end_in(tx, id, "error", Some("hostRestarted"), "hostRestarted", now)?;
            }
            Ok(Recovered {
                sessions: ids.len(),
                uncertain_commands,
            })
        })?;
        if recovered.sessions > 0 {
            self.wake();
        }
        Ok(recovered)
    }
}
