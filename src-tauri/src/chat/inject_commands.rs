//! Commands that put a message into the running turn of a conversation, or take it back (spec 072
//! US9, FR-095, contracts/ipc.md "Message queue").
//!
//! Enter entries use no command here: they go out through `send_message` when their conversation's
//! turn has ended. Only Ctrl+Enter and the "Jetzt senden" button of a chip use
//! [`chat_inject_message`]; the X of a chip marked "Wird eingefügt" uses
//! [`chat_withdraw_injection`].

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use uuid::Uuid;

use super::commands::AttachmentInput;
use super::session::ChatState;
use super::turn::inbox::{AttachmentReader, Entry, ReadAttachments};
use super::turn_slots::Injection;
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::storage::chat_messages as msg_store;
use crate::storage::models as models_store;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InjectMessageArgs {
    pub thread_id: Uuid,
    pub text: String,
    #[serde(default)]
    pub attachments: Vec<AttachmentInput>,
    /// The key the entry was queued with; kept when a queued chip is promoted (FR-092).
    pub idempotency_key: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InjectOutcome {
    /// The turn will store the message before its next model call, or give it back by ending.
    TakenIn,
    /// No turn of that conversation takes it: the window keeps or makes it a plain queue entry.
    NoRunningTurn,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InjectMessageResult {
    pub outcome: InjectOutcome,
}

impl From<Injection> for InjectOutcome {
    fn from(injection: Injection) -> Self {
        match injection {
            Injection::TakenIn => InjectOutcome::TakenIn,
            Injection::NoRunningTurn => InjectOutcome::NoRunningTurn,
        }
    }
}

/// Hands a message to the running turn of `threadId` (FR-095). Answers _taken in_ when the turn will
/// store it or give it back by ending, _no running turn_ when no turn of that conversation runs, its
/// model has no step to inject into, or it is past the point where it takes messages. A retry with
/// the key of a message that is stored already answers _taken in_ and changes nothing (FR-098).
#[tauri::command]
pub async fn chat_inject_message(
    app: AppHandle,
    chat: State<'_, ChatState>,
    state: State<'_, AppState>,
    args: InjectMessageArgs,
) -> Result<InjectMessageResult> {
    if args.text.trim().is_empty() {
        return Err(HaexError::InvalidInput {
            reason: "chat.queue.emptyMessage".into(),
        });
    }
    let outcome = inject(&app, &chat, &state, args).await?;
    Ok(InjectMessageResult { outcome })
}

async fn inject(
    app: &AppHandle,
    chat: &ChatState,
    state: &AppState,
    args: InjectMessageArgs,
) -> Result<InjectOutcome> {
    // Cheapest answer first: a conversation without a running turn needs nothing read.
    let Some(model_id) = chat
        .turns
        .running()
        .into_iter()
        .find(|turn| turn.thread_id == Some(args.thread_id))
        .map(|turn| turn.model_id)
    else {
        return Ok(InjectOutcome::NoRunningTurn);
    };

    let db = state.database()?;
    let key = args.idempotency_key.to_string();
    let (stored, model_capabilities) = db
        .read(move |r| {
            let stored = msg_store::find_by_idempotency_key(r, &key)?.is_some();
            let capabilities = match model_id {
                Some(id) if !stored => {
                    models_store::get_model(r, &id)?.and_then(|row| row.capabilities)
                }
                _ => None,
            };
            Ok((stored, capabilities))
        })
        .await?;
    if stored {
        // The same message is in the history already (a retried call, or the entry went out as a
        // turn of its own): it is stored once and starts nothing (FR-098).
        return Ok(InjectOutcome::TakenIn);
    }

    let opener = app.clone();
    let reader: AttachmentReader = Arc::new(move |files| {
        let (read, excluded) =
            super::attachments::read_usable(&opener, &files, model_capabilities.as_ref());
        ReadAttachments { read, excluded }
    });
    let entry = Entry {
        key: args.idempotency_key,
        text: args.text,
        attachments: args.attachments.into_iter().map(|a| a.path).collect(),
        reader,
    };
    Ok(chat.turns.inject(args.thread_id, entry).into())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawInjectionArgs {
    pub idempotency_key: Uuid,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawInjectionResult {
    /// `false` when the turn took the message already.
    pub withdrawn: bool,
}

/// Removes a message the running turn has not taken yet (the X of a chip marked "Wird eingefügt").
/// `withdrawn: false` means the turn took it: it will be, or already is, in the history.
#[tauri::command]
pub async fn chat_withdraw_injection(
    chat: State<'_, ChatState>,
    args: WithdrawInjectionArgs,
) -> Result<WithdrawInjectionResult> {
    Ok(WithdrawInjectionResult {
        withdrawn: chat.turns.withdraw(args.idempotency_key),
    })
}

#[cfg(test)]
#[path = "inject_commands_tests.rs"]
mod tests;
