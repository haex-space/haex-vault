//! Outputs stored whole (data-model.md, `outputs`) and the `output` command that reads them in
//! chunks. For now an output is the whole of a request whose preview was shortened; the large
//! result of a step follows in a later slice (T050).

use std::sync::Arc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::json;

use super::commands::{Call, Handler, Intake, Reply};
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::{Command, MessageType, Reason};
use crate::agent_host::protocol::limits::OUTPUT_CHUNK_BYTES;

/// Registers `output` in the intake.
pub fn register(intake: &mut Intake) {
    intake.register(MessageType::Output, Arc::new(OutputHandler));
}

struct OutputHandler;

impl Handler for OutputHandler {
    fn handle(&self, tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
        let (Command::Output(body), Some(session)) = (call.command, call.session) else {
            return Ok(Reply::Refused(Reason::Malformed));
        };
        let chunk_limit = u32::try_from(OUTPUT_CHUNK_BYTES).unwrap_or(u32::MAX);
        if !(1..=chunk_limit).contains(&body.length) {
            return Ok(Reply::Refused(Reason::Malformed));
        }
        if tx.session(session)?.is_none() {
            return Ok(Reply::Refused(Reason::UnknownSession));
        }
        let Some((bytes, size)) =
            tx.output_chunk(session, &body.output_id, body.offset, body.length)?
        else {
            return Ok(Reply::Refused(Reason::Malformed));
        };
        Ok(Reply::Accepted(Some(json!({
            "bytes": STANDARD.encode(bytes),
            "size": size,
        }))))
    }
}
