//! The user's answer to a tool call that waits for approval (spec 066 T080). A window
//! (`respond_tool_permission`) and the voice assistant answer through here, so whoever answers
//! first decides and the other one learns about it.

use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

use super::events::{ToolPermissionResolvedEvent, EVENT_TOOL_PERMISSION_RESOLVED};
use super::session::ChatState;
use super::tools::ApprovalDecision;
use crate::error::{HaexError, Result};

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
    let sender = {
        let mut pending = chat
            .pending_tool_approvals
            .lock()
            .map_err(|e| HaexError::CrdtInit {
                reason: format!("chat.pending_tool_approvals mutex poisoned: {e}"),
            })?;
        pending.remove(&request_id)
    };
    let Some(sender) = sender else {
        if chat
            .cancelled_tool_approvals
            .lock()
            .map_err(|e| HaexError::CrdtInit {
                reason: format!("chat.cancelled_tool_approvals mutex poisoned: {e}"),
            })?
            .contains(&request_id)
        {
            return Ok(false);
        }
        return Err(HaexError::InvalidInput {
            reason: format!("no pending tool permission request: {request_id}"),
        });
    };
    // The receiver may already be gone (e.g. the turn ended some other
    // way) — that is not an error for the caller.
    Ok(sender.send(decision).is_ok())
}
