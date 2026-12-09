//! One `result` to one controller (contracts/protocol.md, "Results"): numbered in its result
//! stream, retained and sealed into the outbox in the caller's transaction. The intake answers
//! with it, and so does whoever settles a command later: the end of an upload, or the recovery.

use serde_json::{json, Value};

use super::sessions::fits_recovery_item;
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::{Envelope, MessageType, Outcome, Reason};
use crate::agent_host::protocol::limits::EVENT_VALIDITY_MS;
use crate::agent_host::protocol::seal::{PeerKey, Seal};

/// Whether an accepted output result fits a recovery item for the command nonce.
pub fn output_fits(nonce: &str, data: &Value) -> Result<bool, StoreError> {
    let body = json!({
        "of": nonce,
        "outcome": Outcome::Accepted,
        "data": data,
    });
    fits_recovery_item(MessageType::Result, &body)
}

/// What a result says about the command with the nonce `of`.
pub struct Answer<'a> {
    pub of: &'a str,
    pub outcome: Outcome,
    pub reason: Option<Reason>,
    pub data: Option<Value>,
}

/// Appends the result `answer` for `to` about a command of type `command_type`; its number.
pub fn append(
    tx: &Tx<'_>,
    seal: &dyn Seal,
    to: &PeerKey,
    command_type: &str,
    answer: Answer<'_>,
    now: i64,
) -> Result<u64, StoreError> {
    let mut body = json!({ "of": answer.of, "outcome": answer.outcome });
    if let Some(reason) = answer.reason {
        body["reason"] = json!(reason);
    }
    if let Some(data) = answer.data {
        body["data"] = data;
    }
    tx.append_result(to, command_type, &body, now, &mut |seq| {
        let result = Envelope::new(
            None,
            seq,
            MessageType::Result,
            now,
            now.saturating_add(EVENT_VALIDITY_MS),
            body.clone(),
        );
        let bytes = result.to_bytes().map_err(|e| e.to_string())?;
        seal.seal(to, &bytes, now).map_err(|e| e.to_string())
    })
}
