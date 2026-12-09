//! Outputs stored whole (data-model.md, `outputs`) and the `output` command that fetches one whole
//! (contracts/protocol.md, "Outputs"): a small output inline, a larger one as an encrypted file,
//! uploaded when it is fetched and reused for 24 hours.

use std::sync::Arc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};

use super::blobs::{self, Blobs, Waiter};
use super::commands::{AfterCommit, Call, Handler, Intake, Reply};
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::{Command, MessageType, Reason};
use crate::agent_host::protocol::limits::OUTPUT_INLINE_BYTES;

/// Registers `output` in the intake; larger outputs go through `blobs`.
pub fn register(intake: &mut Intake, blobs: Arc<Blobs>) {
    intake.register(MessageType::Output, Arc::new(OutputHandler { blobs }));
}

struct OutputHandler {
    blobs: Arc<Blobs>,
}

impl Handler for OutputHandler {
    fn handle(&self, tx: &Tx<'_>, call: &Call<'_>) -> Result<Reply, StoreError> {
        let (Command::Output(body), Some(session)) = (call.command, call.session) else {
            return Ok(Reply::Refused(Reason::Malformed));
        };
        if tx.session(session)?.is_none() {
            return Ok(Reply::Refused(Reason::UnknownSession));
        }
        let Some((size, cut, file)) = tx.output_meta(session, &body.output_id)? else {
            return Ok(Reply::Refused(Reason::Malformed));
        };
        if usize::try_from(size).is_ok_and(|size| size <= OUTPUT_INLINE_BYTES) {
            let bytes = tx.output_data(session, &body.output_id)?;
            let mut data = json!({ "size": size, "bytes": STANDARD.encode(bytes) });
            if cut {
                data["truncated"] = Value::Bool(true);
            }
            return Ok(Reply::Accepted(Some(data)));
        }
        if let Some(file) = file.filter(|file| blobs::is_current(file.since, call.now_ms)) {
            if let Some(url) = &file.url {
                return Ok(Reply::Accepted(Some(blobs::file_data(
                    size, cut, &file, url,
                ))));
            }
        }
        let blobs = Arc::clone(&self.blobs);
        let (session, output_id) = (session.to_owned(), body.output_id.clone());
        let (sender, nonce) = (call.sender, call.nonce.to_owned());
        Ok(Reply::Deferred(AfterCommit::new(move |log_id| {
            blobs.fetch(
                &session,
                &output_id,
                Waiter {
                    log_id,
                    sender,
                    nonce,
                },
            );
        })))
    }
}
