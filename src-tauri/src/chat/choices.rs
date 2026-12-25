//! Questions the tool round puts to the user (spec 046, contracts/choice-contract.md): an action
//! that could not resolve an input, or the agent's `ask_user`. The round parks on a oneshot per
//! question and emits `chat-choice-request`; the chat answers through `respond_choice`. The same
//! lifecycle as the tool approvals (`pending_tool_approvals`): no timeout, a cancelled turn drops
//! every open question, and a late answer to a question that is over is harmless.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;
use uuid::Uuid;

use super::events::{ChoiceResolvedEvent, EVENT_CHOICE_RESOLVED};
use super::session::ChatState;
use crate::error::{HaexError, Result};
use crate::locks::lock_or_recover;

/// What the user answered.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChoiceAnswer {
    /// One of the proposed options, by its value.
    Option { value: String },
    /// "Etwas anderes …": the user's own words.
    Text { text: String },
    /// The user declined to answer.
    Cancel,
}

/// The open questions of the running turns, and tombstones of those that are over.
#[derive(Default)]
pub struct PendingChoices {
    pending: Mutex<HashMap<Uuid, oneshot::Sender<ChoiceAnswer>>>,
    /// Session-lifetime tombstones of answered and cancelled questions: a window and the voice
    /// assistant can answer at the same time, and the slower answer is no error.
    over: Mutex<HashSet<Uuid>>,
}

impl PendingChoices {
    /// Opens a question; the round waits on the receiver.
    pub fn open(&self) -> (Uuid, oneshot::Receiver<ChoiceAnswer>) {
        let id = Uuid::new_v4();
        let (sender, receiver) = oneshot::channel();
        lock_or_recover(&self.pending).insert(id, sender);
        (id, receiver)
    }

    /// Delivers the user's answer and returns whether the round still waited for it. An unknown id
    /// is an input error; one that was answered already or whose turn was cancelled is not.
    pub fn resolve(&self, id: Uuid, answer: ChoiceAnswer) -> Result<bool> {
        let mut pending = lock_or_recover(&self.pending);
        let mut over = lock_or_recover(&self.over);
        let Some(sender) = pending.remove(&id) else {
            if over.contains(&id) {
                return Ok(false);
            }
            return Err(HaexError::InvalidInput {
                reason: format!("no pending choice request: {id}"),
            });
        };
        over.insert(id);
        // The round may already be gone (its turn ended some other way).
        Ok(sender.send(answer).is_ok())
    }

    /// Gives up one question the round stopped waiting for.
    pub fn cancel(&self, id: Uuid) {
        let mut pending = lock_or_recover(&self.pending);
        pending.remove(&id);
        lock_or_recover(&self.over).insert(id);
    }

    /// Drops every open question (`abort_turn`); the waiting round sees its receiver fail.
    pub fn cancel_all(&self) {
        let mut pending = lock_or_recover(&self.pending);
        lock_or_recover(&self.over).extend(pending.keys().copied());
        pending.clear();
    }

    /// Drops the open questions among `ids` (one turn's, spec 068 R1); the other turns' questions stay
    /// open. An id that is no longer pending is not remembered as cancelled.
    pub fn cancel_ids(&self, ids: &std::collections::HashSet<Uuid>) {
        let mut pending = lock_or_recover(&self.pending);
        let mut over = lock_or_recover(&self.over);
        for id in ids {
            if pending.remove(id).is_some() {
                over.insert(*id);
            }
        }
    }

    /// Forgets everything when the vault closes.
    pub fn reset(&self) {
        lock_or_recover(&self.pending).clear();
        lock_or_recover(&self.over).clear();
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RespondChoiceArgs {
    pub request_id: Uuid,
    pub answer: ChoiceAnswer,
}

/// Answers an open question and tells every window and the voice assistant that it is over (spec
/// 066 US4). An answer nobody waits for any more is not announced.
pub fn answer(app: &AppHandle, request_id: Uuid, answer: ChoiceAnswer) -> Result<()> {
    let declined = answer == ChoiceAnswer::Cancel;
    let chat = app.state::<ChatState>();
    if !chat.pending_choices.resolve(request_id, answer)? {
        return Ok(());
    }
    let resolved = ChoiceResolvedEvent {
        request_id,
        declined,
    };
    if let Err(error) = app.emit(EVENT_CHOICE_RESOLVED, resolved) {
        log::warn!("chat: could not announce an answered question: {error}");
    }
    Ok(())
}

/// Answers one open `chat-choice-request`. Needs an open vault: not on the gate's app-scoped list.
#[tauri::command]
pub async fn respond_choice(app: AppHandle, args: RespondChoiceArgs) -> Result<()> {
    answer(&app, args.request_id, args.answer)
}

#[cfg(test)]
#[path = "choices_tests.rs"]
mod tests;
