//! Messages the person sent into the running turn, stored between two model calls (spec 072 US9,
//! FR-096 to FR-100, FR-103).
//!
//! The injection point is the end of a tool round that is stored and appended to the request, and
//! that is not the last one allowed: the turn takes what its [`inbox`](super::inbox) holds, stores
//! each message as a user row after the tool results, makes it the parent of the rows that follow,
//! adds it to the request as a plain user message and tells the window. Nothing running is
//! cancelled or repeated. Taking, storing and reporting all happen here, inside the turn task; a
//! stop reaches that task only through the cancel token, which is read once before the entries are
//! taken, so a stop cannot split taking an entry from storing it.

use super::inbox::Entry;
use super::persist::persist_message;
use super::TurnRunner;
use crate::adapters::types::{ChatMessage as LlmMessage, ChatRole};
use crate::chat::events::{MessageInjectedEvent, EVENT_CHAT_MESSAGE_INJECTED};
use crate::chat::send_admission::derive_message_ids;
use crate::locks::lock_or_recover;
use crate::storage::chat_messages::{self as msg_store, ChatMessage, FinishReason, MessageRole};

use super::persist::empty_tool_message;

impl TurnRunner<'_> {
    /// Closes the turn's inbox: it answers _no running turn_ from here on, and what it still held is
    /// dropped unstored (the window keeps those entries as plain queue entries, FR-097).
    pub(super) fn close_inbox(&self) {
        self.chat_state.turns.close_inbox(self.assistant_message_id);
    }

    /// Takes the entries of the inbox and stores them (FR-096). `Err` when a row could not be
    /// written: the turn has ended with the error then.
    ///
    /// Nothing is taken once the turn is cancelled: those entries stay in the inbox, which closes
    /// with the turn, so they are neither stored nor lost (FR-103).
    pub(super) async fn inject_pending(&mut self) -> Result<(), ()> {
        if self.cancel.is_cancelled() {
            return Ok(());
        }
        let entries = self.chat_state.turns.take_inbox(self.assistant_message_id);
        if entries.is_empty() {
            return Ok(());
        }
        for entry in entries {
            self.inject_one(entry).await?;
        }
        // The request must still fit the context after the messages joined it (FR-100).
        let reads = lock_or_recover(&self.chat_state.tool_registry).read_only_names();
        self.fit_request(&reads);
        Ok(())
    }

    async fn inject_one(&mut self, entry: Entry) -> Result<(), ()> {
        let key = entry.key;
        // A replay of the key is the same message: it is stored once and starts nothing (FR-098).
        let key_text = key.to_string();
        let existing = self
            .db
            .read(move |r| msg_store::find_by_idempotency_key(r, &key_text))
            .await;
        match existing {
            Ok(Some(_)) => return Ok(()),
            Ok(None) => {}
            Err(error) => {
                self.fail(format!("persist failed: {error}"));
                return Err(());
            }
        }

        // The files are read now, when the turn takes the message, never earlier (FR-092).
        let reader = entry.reader.clone();
        let files = entry.attachments.clone();
        let read = tokio::task::spawn_blocking(move || reader(files))
            .await
            .unwrap_or_default();

        let message_id = derive_message_ids(&key.to_string()).0;
        let created_at = self.bump_created_at();
        let row = ChatMessage {
            role: MessageRole::User,
            content: entry.text.clone(),
            provider_id: self.session.provider_id,
            model_id: Some(self.session.model_id.clone()),
            finish_reason: Some(FinishReason::Complete),
            created_at,
            idempotency_key: Some(key.to_string()),
            ..empty_tool_message(message_id, self.thread_id, Some(self.parent_id))
        };
        if let Err(reason) = persist_message(self.db, row).await {
            self.fail(reason);
            return Err(());
        }
        self.parent_id = message_id;
        let message = LlmMessage {
            role: ChatRole::User,
            attachments: read.read,
            content: entry.text,
        };
        self.seen.extend(std::slice::from_ref(&message));
        self.request.messages.push(message);
        self.emit_event(
            EVENT_CHAT_MESSAGE_INJECTED,
            MessageInjectedEvent {
                thread_id: self.thread_id,
                user_message_id: message_id,
                idempotency_key: key,
                excluded_attachments: read.excluded,
            },
        );
        Ok(())
    }

    /// Fits the request to the model's context where the adapter reports one, so the engine never
    /// refuses a prompt that grew by a tool round or an injected message (spec 086).
    pub(super) fn fit_request(&mut self, reads: &std::collections::HashSet<String>) {
        let adapter = &self.session.adapter;
        if let Some(limit) = adapter.context_limit() {
            super::fit::fit(
                &mut self.request,
                limit,
                &|request| adapter.count_tokens(request),
                reads,
            );
        }
    }
}
