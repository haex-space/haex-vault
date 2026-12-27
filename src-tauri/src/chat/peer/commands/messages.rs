//! Messages of contact conversations (spec 072 US2, contracts/ipc.md): send, send again, list and
//! mark read. Sending queues; the delivery service of the open vault publishes.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};
use uuid::Uuid;

use crate::chat::peer::delivery::now_ms;
use crate::chat::peer::messages::{self, Page, PeerMessage, PAGE};
use crate::chat::peer::session::{PeerRegistry, Session};
use crate::chat::peer::{long_text, outbox, send};
use crate::error::{HaexError, Result};
use crate::state::AppState;
use crate::state_utils::active_database;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendArgs {
    pub thread_id: String,
    pub text: String,
    /// A UUID the window makes once per message; a retry with the same key sends nothing twice.
    pub idempotency_key: String,
    /// Files to send with it (US3); each is uploaded before the message is queued.
    #[serde(default)]
    pub files: Vec<crate::files::picked::PickedFile>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SentMessage {
    pub message_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageArgs {
    pub message_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadArgs {
    pub thread_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListArgs {
    pub thread_id: String,
    /// Only messages with an earlier `sortAt` (the next older page).
    pub before: Option<i64>,
    /// The id of the message `before` belongs to: older ones with the same `sortAt` follow too.
    pub before_id: Option<String>,
    pub limit: Option<u32>,
}

/// The chat session of the open vault. Every command that sends, receives or answers over the
/// delivery goes through here; the published test vault has none (spec 111 FR-004, SC-004), so each
/// of them refuses with the published-test-vault reason before it looks for a session.
pub(crate) fn session<R: Runtime>(app: &AppHandle<R>) -> Result<Arc<Session>> {
    app.state::<AppState>().ensure_not_published_test_vault()?;
    app.try_state::<Arc<PeerRegistry>>()
        .ok_or_else(|| HaexError::NotFound {
            name: "chat session".into(),
        })?
        .require()
}

pub(super) fn uuid(raw: &str, name: &str) -> Result<Uuid> {
    Uuid::parse_str(raw).map_err(|_| HaexError::InvalidInput {
        reason: format!("{name} must be a valid UUID"),
    })
}

/// Sends a text to a direct conversation or a note (FR-010, FR-012): as a message of its own, or,
/// when it does not fit one wrap with its files, as a message file with a preview.
#[tauri::command]
pub async fn chat_peer_send(
    app: AppHandle,
    state: State<'_, AppState>,
    args: SendArgs,
) -> Result<SentMessage> {
    let thread_id = uuid(&args.thread_id, "threadId")?;
    let event_id = uuid(&args.idempotency_key, "idempotencyKey")?
        .simple()
        .to_string();
    if !args.files.is_empty() {
        let message_id =
            super::files::send_with_files(&app, thread_id, &event_id, &args.text, args.files)
                .await?;
        return Ok(SentMessage {
            message_id: message_id.to_string(),
        });
    }
    let session = session(&app)?;
    let db = active_database(&state)?;
    let message_id = long_text::send_text(&db, &session, thread_id, &event_id, &args.text).await?;
    Ok(SentMessage {
        message_id: message_id.to_string(),
    })
}

/// "Erneut senden" for a failed message (US2 scenario 4).
#[tauri::command]
pub async fn chat_peer_resend(
    app: AppHandle,
    state: State<'_, AppState>,
    args: MessageArgs,
) -> Result<()> {
    let message_id = uuid(&args.message_id, "messageId")?.to_string();
    let session = session(&app)?;
    let db = active_database(&state)?;
    let now = now_ms();
    let found = db
        .write(move |tx| Ok(outbox::resend(tx, &message_id, now)?))
        .await?;
    if !found {
        return Err(HaexError::InvalidInput {
            reason: "chat.error.resendElsewhere".into(),
        });
    }
    session.kick.notify_one();
    Ok(())
}

/// The messages of a contact conversation, oldest first.
#[tauri::command]
pub async fn chat_peer_messages_list(
    app: AppHandle,
    state: State<'_, AppState>,
    args: ListArgs,
) -> Result<Vec<PeerMessage>> {
    let thread_id = uuid(&args.thread_id, "threadId")?;
    let before_id = match &args.before_id {
        Some(id) => uuid(id, "beforeId")?,
        None => Uuid::nil(),
    };
    let page = Page {
        before: args.before.map(|sort_at| (sort_at, before_id)),
        limit: args.limit.unwrap_or(PAGE).clamp(1, 1_000),
    };
    let own = session(&app)?.me.vault_hex.clone();
    let db = active_database(&state)?;
    db.read(move |r| Ok(messages::list(r, &own, thread_id, page)?))
        .await
}

/// Marks a conversation read up to its newest message (FR-022) and sends the read receipt
/// (FR-024).
#[tauri::command]
pub async fn chat_conversation_read(
    app: AppHandle,
    state: State<'_, AppState>,
    args: ThreadArgs,
) -> Result<()> {
    let thread_id = uuid(&args.thread_id, "threadId")?;
    let session = session(&app)?;
    let db = active_database(&state)?;
    let me = session.me.clone();
    let now = now_ms();
    let queued = db
        .write(move |tx| {
            let upto = messages::newest(tx, thread_id)?;
            Ok(send::read_up_to(tx, &me, thread_id, upto, now)?)
        })
        .await?;
    if queued {
        session.kick.notify_one();
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewingArgs {
    /// An id the view makes once, so two open chat tabs do not overwrite each other.
    pub view_id: String,
    /// The conversation the view shows while it is the active tab of a focused window.
    pub thread_id: Option<String>,
}

/// Which conversation a view shows in a focused window: no notification for it then (FR-023).
#[tauri::command]
pub fn chat_conversation_viewing(app: AppHandle, args: ViewingArgs) -> Result<()> {
    let _ = app.manage(Arc::new(PeerRegistry::default()));
    if let Some(registry) = app.try_state::<Arc<PeerRegistry>>() {
        registry.set_viewing(args.view_id, args.thread_id);
    }
    Ok(())
}
