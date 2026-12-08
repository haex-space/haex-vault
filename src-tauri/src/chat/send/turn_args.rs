//! What a turn is started with, and what starting it returns.

use crate::chat::reply_language::ReplyLanguage;
use crate::storage::chat_threads::ThreadOrigin;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;
/// Receives every event of a turn by name, before and after the turn is spawned.
pub type Emit = Arc<dyn Fn(&'static str, Value) + Send + Sync>;

/// One turn to start.
pub struct StartTurn {
    /// `None` creates a new thread.
    pub thread_id: Option<Uuid>,
    pub content: String,
    /// Stored on a thread this turn creates; `None` is a typed conversation (spec 066).
    pub origin: Option<ThreadOrigin>,
    /// Stable across every retry of the same send; non-empty (see [`resolve_idempotent_send`](super::resolve_idempotent_send)).
    pub idempotency_key: String,
    /// System prompt for this generation only; not persisted.
    pub system_prompt: Option<String>,
    /// The window's offset from UTC in minutes, so the model is told the user's local date and
    /// time; `None` tells it the time in UTC.
    pub utc_offset_minutes: Option<i32>,
    /// The language a spoken turn is answered in: the one its conversation is held in. `None`
    /// takes the interface language (spec 066 FR-002a).
    pub reply_language: Option<ReplyLanguage>,
    /// Cap on generated tokens; `None` uses the adapter default.
    pub max_new_tokens: Option<usize>,
    /// The selected reasoning option (spec 012); dropped when the model no longer offers it.
    pub reasoning_option: Option<String>,
    /// Files attached to this message only (spec 011); read fresh here (FR-018).
    pub attachments: Vec<crate::files::PickedFile>,
    pub emit: Emit,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageResult {
    pub thread_id: Uuid,
    pub user_message_id: Uuid,
    pub assistant_message_id: Uuid,
    /// Names of attachments that were staged but could not be read at send
    /// time (FR-018 — e.g. deleted from disk after being attached) and
    /// were therefore excluded; the rest of the message still sent. Empty
    /// on the common path, and always empty for a duplicate/idempotent
    /// retry (nothing new was read for those).
    #[serde(default)]
    pub excluded_attachments: Vec<String>,
}
