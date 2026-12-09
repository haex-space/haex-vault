//! The command log (FR-010): every command that reaches the intake leaves one row, whatever
//! became of it.

use super::store::{Store, StoreError, Tx};
use crate::agent_host::protocol::envelope::Reason;
use crate::agent_host::protocol::seal::PeerKey;
use haex_crdt::rusqlite::params;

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
    /// Accepted, but `interrupt` or `stop` overtook it before it reached the agent.
    Cancelled,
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
            Self::Cancelled => "cancelled",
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

/// Keeps the nonce of a command whose result is appended later (data-model.md, `command_log`).
pub fn remember_nonce(tx: &Tx<'_>, id: i64, nonce: &str) -> Result<(), StoreError> {
    tx.tx.execute(
        "UPDATE command_log SET nonce = ?2 WHERE id = ?1",
        params![id, nonce],
    )?;
    Ok(())
}

/// The `output` commands still waiting for their upload: log id, sender and nonce, oldest first.
pub fn pending_outputs(tx: &Tx<'_>) -> Result<Vec<(i64, PeerKey, String)>, StoreError> {
    let mut statement = tx.tx.prepare(
        "SELECT id, sender, nonce FROM command_log \
         WHERE type = 'output' AND outcome = ?1 AND nonce IS NOT NULL ORDER BY id",
    )?;
    let rows = statement.query_map(params![LogOutcome::AcceptedPending.as_str()], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, Vec<u8>>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut found = Vec::new();
    for row in rows {
        let (id, sender, nonce) = row?;
        let sender: [u8; 32] = sender
            .try_into()
            .map_err(|_| StoreError::Corrupt("a logged sender is not a key"))?;
        found.push((id, PeerKey(sender), nonce));
    }
    Ok(found)
}

/// Sets the outcome (and reason) of an `accepted-pending` command whose result was appended late.
pub fn settle_with(
    tx: &Tx<'_>,
    id: i64,
    outcome: LogOutcome,
    reason: Option<Reason>,
) -> Result<(), StoreError> {
    tx.tx.execute(
        "UPDATE command_log SET reason = ?2 WHERE id = ?1",
        params![id, reason.map(Reason::as_str)],
    )?;
    settle_in(tx, id, outcome)
}

/// Sets what became of an `accepted-pending` command once its call to the agent is over.
pub fn settle(store: &Store, id: i64, outcome: LogOutcome) -> Result<(), StoreError> {
    store.transaction(|tx| settle_in(tx, id, outcome))
}

/// Sets every `accepted-pending` command to `delivery-uncertain`: after a restart nobody knows
/// whether it reached the agent, and it is never delivered again. Returns how many.
pub fn settle_all_pending(tx: &Tx<'_>) -> Result<usize, StoreError> {
    Ok(tx.tx.execute(
        "UPDATE command_log SET outcome = ?1 WHERE outcome = ?2",
        params![
            LogOutcome::DeliveryUncertain.as_str(),
            LogOutcome::AcceptedPending.as_str()
        ],
    )?)
}

/// The same inside a transaction of the caller.
pub fn settle_in(tx: &Tx<'_>, id: i64, outcome: LogOutcome) -> Result<(), StoreError> {
    let changed = tx.tx.execute(
        "UPDATE command_log SET outcome = ?2 WHERE id = ?1 AND outcome = ?3",
        params![id, outcome.as_str(), LogOutcome::AcceptedPending.as_str()],
    )?;
    if changed == 1 {
        Ok(())
    } else {
        Err(StoreError::Corrupt("no pending log row to settle"))
    }
}
