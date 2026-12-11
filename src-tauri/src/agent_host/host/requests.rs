//! Questions and approvals (data-model.md, "Request"): a request opens when the agent asks, is
//! answered by the first valid answer or closed when the session ends or is interrupted. Each
//! change is written in one transaction with its event; the session is `waiting` while a request
//! is open. A preview that had to be shortened is marked, and the whole request is stored as an
//! output that the controller fetches before it offers an answer (spec, Session 2026-12-07).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::{json, Value};

use super::agent::RequestKind;
use super::request_store::RequestState;
use super::sessions::{fits_recovery_item, shorten, Sessions};
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::{MessageType, Reason};
use crate::agent_host::protocol::limits::{OUTPUT_MAX_BYTES, REQUEST_PREVIEW_BYTES};
use crate::agent_host::protocol::seal::PeerKey;

/// The longest request id the host takes from an agent; a longer one is no request.
pub const REQUEST_ID_MAX_BYTES: usize = 128;

/// A question or approval as the agent asked it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked<'a> {
    pub request_id: &'a str,
    pub kind: RequestKind,
    pub prompt: &'a str,
    pub options: &'a [String],
}

fn kind_str(kind: RequestKind) -> &'static str {
    match kind {
        RequestKind::Question => "question",
        RequestKind::Approval => "approval",
    }
}

/// The options that fit `budget` bytes together, the last one cut at a character boundary, and
/// whether anything was left out.
fn preview_options(options: &[String], budget: usize) -> (Vec<&str>, bool) {
    let mut left = budget;
    let mut shown = Vec::new();
    for option in options {
        let (part, cut) = shorten(option, left);
        if cut && part.is_empty() {
            return (shown, true);
        }
        left -= part.len();
        shown.push(part);
        if cut {
            return (shown, true);
        }
    }
    (shown, false)
}

/// The body of a `request` event with previews of at most `budget` bytes each.
fn request_body(asked: &Asked<'_>, budget: usize) -> (Value, bool) {
    let (prompt, prompt_cut) = shorten(asked.prompt, budget);
    let (options, options_cut) = preview_options(asked.options, budget);
    let truncated = prompt_cut || options_cut;
    let body = json!({
        "requestId": asked.request_id,
        "kind": kind_str(asked.kind),
        "prompt": prompt,
        "options": options,
        "truncated": truncated,
        "outputId": Value::Null,
    });
    (body, truncated)
}

impl Sessions {
    /// Opens a request of session `id` with its `request` event and, if the session was
    /// running, the `state` event to `waiting`. Returns `false` and changes nothing when the
    /// session already has a request with this id.
    pub(crate) fn open_request(
        &self,
        tx: &Tx<'_>,
        id: &str,
        asked: &Asked<'_>,
        now: i64,
    ) -> Result<bool, StoreError> {
        if !tx.insert_request(id, asked.request_id, kind_str(asked.kind), now)? {
            return Ok(false);
        }
        let (mut body, mut truncated) = request_body(asked, REQUEST_PREVIEW_BYTES);
        // Escaping and the output reference can make previews longer than their bytes: halve
        // until the final event, including its reference, fits.
        let mut budget = REQUEST_PREVIEW_BYTES;
        let mut output_id = None;
        loop {
            if truncated {
                let id = output_id.get_or_insert_with(|| uuid::Uuid::new_v4().to_string());
                body["outputId"] = Value::String(id.clone());
            }
            if fits_recovery_item(MessageType::Request, &body)? {
                break;
            }
            budget /= 2;
            if budget == 0 {
                return Err(StoreError::Corrupt("a request cannot fit the recovery cap"));
            }
            (body, _) = request_body(asked, budget);
            truncated = true;
        }
        if truncated {
            let whole = json!({
                "requestId": asked.request_id,
                "kind": kind_str(asked.kind),
                "prompt": asked.prompt,
                "options": asked.options,
            });
            let whole = serde_json::to_vec(&whole)?;
            if whole.len() > OUTPUT_MAX_BYTES {
                // A request larger than the file limit cannot be fetched whole. Keep its prompt
                // as a raw step instead so the controller never sees an answerable, incomplete request.
                return Ok(false);
            }
            let output_id = output_id.expect("a truncated request has an output id");
            tx.insert_output(id, &output_id, "request", &whole)?;
            body["truncated"] = Value::Bool(true);
            body["outputId"] = Value::String(output_id);
        }
        self.append(tx, id, MessageType::Request, &body, now)?;
        self.change_state(tx, id, "running", "waiting", now)?;
        Ok(true)
    }

    /// Answers an open request of session `id` for `by`: the `answered` event and, when no
    /// request stays open, the `state` event back to `running`. A request that is not open is
    /// refused, and so is one of another session (it is not found here).
    pub(crate) fn answer_request(
        &self,
        tx: &Tx<'_>,
        id: &str,
        request_id: &str,
        by: &PeerKey,
        now: i64,
    ) -> Result<Result<(), Reason>, StoreError> {
        match tx.request_state(id, request_id)? {
            None | Some(RequestState::Closed) => return Ok(Err(Reason::NotOpen)),
            Some(RequestState::Answered) => return Ok(Err(Reason::AlreadyAnswered)),
            Some(RequestState::Open) => {}
        }
        if !tx.answer_request(id, request_id, by, now)? {
            return Err(StoreError::Corrupt("an open request could not be answered"));
        }
        let body = json!({ "requestId": request_id, "by": URL_SAFE_NO_PAD.encode(by.0) });
        self.append(tx, id, MessageType::Answered, &body, now)?;
        if tx.open_requests(id)? == 0 {
            self.change_state(tx, id, "waiting", "running", now)?;
        }
        Ok(Ok(()))
    }

    /// Closes every open request of session `id` with `reason`, one `closed` event each; the
    /// session's state is left to the caller. Returns how many were closed.
    pub(crate) fn close_requests(
        &self,
        tx: &Tx<'_>,
        id: &str,
        reason: &str,
        now: i64,
    ) -> Result<usize, StoreError> {
        let closed = tx.close_requests(id, reason, now)?;
        for request_id in &closed {
            let body = json!({ "requestId": request_id, "reason": reason });
            self.append(tx, id, MessageType::Closed, &body, now)?;
        }
        Ok(closed.len())
    }

    /// Closes a request whose answer was cancelled before it reached the agent, with its
    /// `closed` event.
    pub(crate) fn close_answered_request(
        &self,
        tx: &Tx<'_>,
        id: &str,
        request_id: &str,
        reason: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        if tx.close_answered_request(id, request_id, reason, now)? {
            let body = json!({ "requestId": request_id, "reason": reason });
            self.append(tx, id, MessageType::Closed, &body, now)?;
        }
        Ok(())
    }

    /// Moves session `id` from state `from` to `to` with its `state` event; nothing when the
    /// session is in another state.
    pub(crate) fn change_state(
        &self,
        tx: &Tx<'_>,
        id: &str,
        from: &str,
        to: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        let Some(session) = tx.session(id)? else {
            return Err(StoreError::Corrupt("a session to update does not exist"));
        };
        if session.state != from {
            return Ok(());
        }
        tx.set_session_state(id, to, None, None)?;
        self.append(
            tx,
            id,
            MessageType::State,
            &json!({ "state": to, "reason": Value::Null }),
            now,
        )?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;
