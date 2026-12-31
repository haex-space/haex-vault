//! The user's answer to a tool call that waits for approval (spec 066 T080). A window
//! (`respond_tool_permission`) and the voice assistant answer through here, so whoever answers
//! first decides and the other one learns about it.
//!
//! Every waiting call also stands in the register of [`crate::consent`] (spec 126 T020): its entry
//! lives beside the channel of the call, so that whatever takes the call away closes the question.

use std::sync::{Arc, Mutex, OnceLock};

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;
use uuid::Uuid;

use super::events::{ToolPermissionResolvedEvent, EVENT_TOOL_PERMISSION_RESOLVED};
use super::session::ChatState;
use super::tools::{ApprovalDecision, RiskClass};
use crate::adapters::cli_delegate::PendingToolApprovals;
use crate::consent::{self, Asker, ConsentKind, Effect, Facts, Lasts, OpenTicket};
use crate::error::{HaexError, Result};
use crate::locks::lock_or_recover;

/// A tool call that waits for the user.
pub struct PendingApproval {
    sender: oneshot::Sender<ApprovalDecision>,
    /// `None` only where a test stands in for the call.
    question: Option<OpenTicket>,
}

impl PendingApproval {
    /// Closes the question and hands the decision to the call.
    pub fn send(self, decision: ApprovalDecision) -> std::result::Result<(), ApprovalDecision> {
        // First, so that the register never asks about an answered question.
        drop(self.question);
        self.sender.send(decision)
    }
}

impl From<oneshot::Sender<ApprovalDecision>> for PendingApproval {
    fn from(sender: oneshot::Sender<ApprovalDecision>) -> Self {
        Self {
            sender,
            question: None,
        }
    }
}

/// What the user is asked when a tool call of the conversation `thread` waits. A write to the
/// shared memory has its own kind, as the window shows the text beside it.
pub(crate) fn facts(thread: Uuid, tool: &str, risk: RiskClass, memory_write: bool) -> Facts {
    let kind = if memory_write {
        ConsentKind::MemoryWrite
    } else {
        ConsentKind::ToolCall
    };
    let effect = match risk {
        RiskClass::Safe | RiskClass::Change => Effect::Reversible,
        RiskClass::Risky => Effect::ForGood,
    };
    let mut facts = Facts::new(kind, Asker::Conversation(thread), Lasts::Once, effect);
    facts.action = Some(tool.to_owned());
    facts
}

/// Parks the call `request_id` and enters its question. The caller announces it to the window and
/// awaits the receiver; it fails when the call was taken away.
pub(crate) fn open(
    pending: &PendingToolApprovals,
    request_id: Uuid,
    facts: Facts,
) -> oneshot::Receiver<ApprovalDecision> {
    let (sender, receiver) = oneshot::channel();
    // Weak: the entry below is kept in the map it would otherwise hold.
    let calls = Arc::downgrade(pending);
    let decide = move |yes: bool| {
        let Some(calls) = calls.upgrade() else {
            return false;
        };
        let call = lock_or_recover(&calls).remove(&request_id);
        let decision = if yes {
            ApprovalDecision::Allow
        } else {
            ApprovalDecision::Deny
        };
        let taken = call.is_some_and(|call| call.send(decision).is_ok());
        if taken {
            announce_elsewhere(request_id, decision);
        }
        taken
    };
    // Under the lock, so that no decision looks for the call before it is there.
    let mut calls = lock_or_recover(pending);
    let question =
        consent::register().enter(&request_id.to_string(), facts, None, Box::new(decide));
    calls.insert(
        request_id,
        PendingApproval {
            sender,
            question: Some(question),
        },
    );
    receiver
}

/// Closes the question of a call that gave up waiting, as a deadline that drops it does. The call
/// stays parked, so that a late click is still taken for a late one.
pub(crate) struct Withdraws<'a>(pub &'a PendingToolApprovals, pub Uuid);

impl Drop for Withdraws<'_> {
    fn drop(&mut self) {
        if let Some(call) = lock_or_recover(self.0).get_mut(&self.1) {
            call.question = None;
        }
    }
}

type Announce = Box<dyn Fn(ToolPermissionResolvedEvent) + Send + Sync>;

static ANNOUNCE: OnceLock<Mutex<Option<Announce>>> = OnceLock::new();

/// Set from `setup()`: how the window hears of a decision that came through the register.
pub(crate) fn on_register_decision(app: AppHandle) {
    let announce = move |resolved| {
        if let Err(error) = app.emit(EVENT_TOOL_PERMISSION_RESOLVED, resolved) {
            log::warn!("chat: could not announce a decided approval: {error}");
        }
    };
    *lock_or_recover(ANNOUNCE.get_or_init(Default::default)) = Some(Box::new(announce));
}

fn announce_elsewhere(request_id: Uuid, decision: ApprovalDecision) {
    if let Some(announce) = lock_or_recover(ANNOUNCE.get_or_init(Default::default)).as_ref() {
        announce(ToolPermissionResolvedEvent {
            request_id,
            allowed: decision == ApprovalDecision::Allow,
        });
    }
}

/// Decides an open request and tells every window and the voice assistant that it is over. A
/// decision nobody waits for any more is not announced: the step did not run, whatever it says.
pub fn decide(app: &AppHandle, request_id: Uuid, decision: ApprovalDecision) -> Result<()> {
    if !resolve(&app.state::<ChatState>(), request_id, decision)? {
        return Ok(());
    }
    let resolved = ToolPermissionResolvedEvent {
        request_id,
        allowed: decision == ApprovalDecision::Allow,
    };
    if let Err(error) = app.emit(EVENT_TOOL_PERMISSION_RESOLVED, resolved) {
        log::warn!("chat: could not announce a decided approval: {error}");
    }
    Ok(())
}

/// Hands `decision` to the waiting call and returns whether it still waited. A late reply to a
/// cancelled request is a no-op, while an unknown id remains an input error.
pub fn resolve(chat: &ChatState, request_id: Uuid, decision: ApprovalDecision) -> Result<bool> {
    let call = {
        let mut pending = lock_or_recover(&chat.pending_tool_approvals);
        pending.remove(&request_id)
    };
    let Some(call) = call else {
        if lock_or_recover(&chat.cancelled_tool_approvals).contains(&request_id) {
            return Ok(false);
        }
        return Err(HaexError::InvalidInput {
            reason: format!("no pending tool permission request: {request_id}"),
        });
    };
    // The receiver may already be gone (e.g. the turn ended some other
    // way) — that is not an error for the caller.
    Ok(call.send(decision).is_ok())
}

#[cfg(test)]
#[path = "approvals_tests.rs"]
mod tests;
