//! The `input` event (amendment 2026-12-22, spec FR-012b; data-model.md, "Events of a session"):
//! who gave the agent input, a controller with an accepted `instruction` or `interrupt` or the
//! person at the machine, so that every controller sees it and an instruction written before it
//! is `outdated`. Its text is shortened as a step's is, with the whole stored as an output.

use serde_json::{json, Value};

use super::sessions::{fits_recovery_item, shorten, Sessions};
use super::store::{StoreError, Tx};
use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::protocol::limits::STEP_TEXT_BYTES;

/// The `by` of what the person did at the machine.
pub const MACHINE: &str = "machine";

/// `body` with `text` shortened to `STEP_TEXT_BYTES` and further until the event fits a recovery
/// page, `outputId` and `truncated`; the id of the output that keeps the whole text, when the host
/// cut it. `cut_before` marks a text the agent had shortened already.
pub(crate) fn capped_text(
    kind: MessageType,
    mut body: Value,
    text: &str,
    cut_before: bool,
) -> Result<(Value, Option<String>), StoreError> {
    let (shown, cut) = shorten(text, STEP_TEXT_BYTES);
    // What the host cuts is stored whole and named; what the agent cut before is only marked.
    let mut output_id = cut.then(|| uuid::Uuid::new_v4().to_string());
    body["text"] = json!(shown);
    body["outputId"] = json!(output_id);
    body["truncated"] = json!(cut || cut_before);
    loop {
        if fits_recovery_item(kind, &body)? {
            return Ok((body, output_id));
        }
        let mut shortened = body["text"].as_str().unwrap_or_default().to_owned();
        if shortened.pop().is_none() {
            return Err(StoreError::Corrupt("a text cannot fit the recovery cap"));
        }
        let id = output_id.get_or_insert_with(|| uuid::Uuid::new_v4().to_string());
        body["outputId"] = Value::String(id.clone());
        body["text"] = Value::String(shortened);
        body["truncated"] = Value::Bool(true);
    }
}

impl Sessions {
    /// Appends an `input` event of session `id`: `by` a controller key or [`MACHINE`], `kind`
    /// `instruction` or `interrupt`.
    pub(crate) fn append_input(
        &self,
        tx: &Tx<'_>,
        id: &str,
        by: &str,
        kind: &str,
        text: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        let body = json!({ "by": by, "kind": kind });
        let (body, output_id) = capped_text(MessageType::Input, body, text, false)?;
        if let Some(output_id) = &output_id {
            tx.insert_output(id, output_id, "input", text.as_bytes())?;
        }
        self.append(tx, id, MessageType::Input, &body, now)?;
        Ok(())
    }

    /// Takes an `input` line of the agent of session `id`: text typed at the machine.
    pub(crate) fn record_machine_input(&self, id: &str, text: &str) -> Result<(), StoreError> {
        let now = self.now();
        self.store()
            .transaction(|tx| self.append_input(tx, id, MACHINE, "instruction", text, now))?;
        self.wake();
        Ok(())
    }
}
