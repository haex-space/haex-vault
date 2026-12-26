//! Writing the user turn of a send, and taking it back when the turn cannot start.

use super::super::send_admission::{persist_send_transaction, PersistedSend};
use super::super::turn::now_ms;
use super::StartTurn;
use crate::chat::session::ActiveSession;
use crate::error::{HaexError, Result};
use crate::storage::{
    chat_messages::{self as msg_store},
    chat_threads as thread_store,
};
use crate::vault_gate::VaultDb;
use uuid::Uuid;

/// Removes the user turn and, when this send created it, its empty thread after startup failed
/// before `run_turn` could persist the assistant row.
pub(super) async fn cleanup_staged_send(
    db: crate::vault_gate::VaultDb,
    user_message_id: Uuid,
    thread_id: Uuid,
    is_new_thread: bool,
) -> Result<()> {
    let cleanup = db
        .write(move |tx| {
            msg_store::delete_message(tx, user_message_id)?;
            if is_new_thread && msg_store::list_messages(tx, thread_id)?.is_empty() {
                thread_store::delete_thread(tx, thread_id)?;
            }
            Ok(())
        })
        .await;

    cleanup.map_err(|error| HaexError::CrdtInit {
        reason: format!("failed to clean up staged message or thread: {error}"),
    })
}

/// A persisted send whose turn has not started yet.
pub(super) struct Staged {
    pub(super) db: VaultDb,
    pub(super) user_message_id: Uuid,
    pub(super) thread_id: Uuid,
    pub(super) is_new_thread: bool,
}

impl Staged {
    /// Passes `step` on; a failed one takes the send back first, so a retry sends anew.
    pub(super) async fn or_take_back<T>(&self, step: Result<T>) -> Result<T> {
        let error = match step {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        if let Err(cleanup_error) = cleanup_staged_send(
            self.db.clone(),
            self.user_message_id,
            self.thread_id,
            self.is_new_thread,
        )
        .await
        {
            return Err(HaexError::CrdtInit {
                reason: format!("starting the turn: {error}; {cleanup_error}"),
            });
        }
        Err(error)
    }
}

/// Writes the user turn of `turn` with the model of `session`, or finds the send it repeats.
pub(super) async fn persist_send(
    db: &VaultDb,
    turn: &StartTurn,
    session: &ActiveSession,
) -> Result<PersistedSend> {
    let persist_key = turn.idempotency_key.clone();
    let persist_thread_id = turn.thread_id;
    let persist_content = turn.content.clone();
    let persist_origin = turn.origin;
    let persist_provider_id = session.provider_id;
    let persist_model_id = session.model_id.clone();
    let persisted = db
        .write(move |tx| {
            persist_send_transaction(
                tx,
                &persist_key,
                persist_thread_id,
                &persist_content,
                persist_origin,
                persist_provider_id,
                &persist_model_id,
                now_ms(),
            )
        })
        .await?;
    Ok(persisted)
}
