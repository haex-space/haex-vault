//! The command log (FR-010): every command that reaches the intake leaves one row, whatever
//! became of it.

use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::Reason;
use crate::agent_host::protocol::seal::PeerKey;

/// What became of a command, as the log names it (data-model.md `command_log`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogOutcome {
    /// Run, with its effect on the host recorded.
    Accepted,
    /// Accepted, but the call to the agent is not yet confirmed; set again once it is, or to
    /// `DeliveryUncertain` when the agent's control reports an error.
    AcceptedPending,
    Refused,
    DeliveryUncertain,
    /// A message of a type this version does not know or that is no command: logged, not answered.
    Ignored,
}

impl LogOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::AcceptedPending => "accepted-pending",
            Self::Refused => "refused",
            Self::DeliveryUncertain => "delivery-uncertain",
            Self::Ignored => "ignored",
        }
    }
}

/// Writes the log row of a command in the transaction `tx`.
pub fn record(
    tx: &Tx<'_>,
    at: i64,
    sender: &PeerKey,
    session_id: Option<&str>,
    kind: &str,
    outcome: LogOutcome,
    reason: Option<Reason>,
) -> Result<i64, StoreError> {
    tx.log_command(
        at,
        sender,
        session_id,
        kind,
        outcome.as_str(),
        reason.map(Reason::as_str),
    )
}
