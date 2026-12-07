//! Starting a chat turn: admission, persistence, the request and the first step (spec 066 T038,
//! research R1).
//!
//! `send_message` (typed, `chat/commands.rs`) and the voice assistant (`assistant::turn`) both start
//! turns here, so a spoken turn is stored, built and locked exactly like a typed one. The caller
//! passes an `emit` closure that receives every event of the turn; the command forwards them to the
//! window, the assistant forwards them to the window and to the voice.
//!
//! The phases share `db`, `chat` and the clean-up of a send that failed to start, which is why they
//! stay in one function: idempotency admission and the transactional persist (delegating to
//! `send_admission`), building the `ChatRequest` from history, starting the first step
//! (`turn::start_step_stream`), and spawning `turn::run_turn` for the rest of the turn.

use crate::adapters::cli_delegate::autonomy::AutonomyMode;
use crate::adapters::types::ChatRequest;
use crate::chat::events::EVENT_CHAT_TOOL_AVAILABILITY;
use crate::chat::reply_language::read_typed;
use crate::chat::tools::availability::ToolAvailabilityEvent;
use crate::chat::tools::offer::with_search;
use crate::chat::tools::prompt::{system_prompt_with, SearchPrompt};
use crate::error::{HaexError, Result};
use crate::local_time::Clock;
use crate::state::AppState;
use crate::storage::providers::ProviderKind;
use crate::storage::{
    chat_messages::{self as msg_store},
    models as models_store,
};
use serde_json::Value;
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

use super::send_admission::{
    derive_message_ids, resolve_idempotent_send, IdempotentSend, PersistedSend,
};
use super::session::ChatState;
use super::turn::{run_turn, start_step_stream, StreamStartError};

mod first_step;
mod history;
mod staging;
mod turn_args;

use first_step::{first_step_offer, FirstStepOffer};
pub(crate) use history::{
    history_to_messages, reasoning_requested_for, validated_reasoning_option,
};
use staging::{cleanup_staged_send, persist_send};
pub use turn_args::{Emit, SendMessageResult, StartTurn};

/// Persists the user message, starts the first step and spawns the rest of the turn; returns the
/// ids the caller follows the turn by. The assistant message is inserted on completion.
pub async fn start_turn(app: &AppHandle, turn: StartTurn) -> Result<SendMessageResult> {
    if turn.idempotency_key.trim().is_empty() {
        return Err(HaexError::InvalidIdempotencyKey);
    }
    let state = app.state::<AppState>();
    let chat = app.state::<ChatState>();

    // Reserve before reading the vault, while still letting an idempotent retry return its existing
    // ids when a turn already owns the reservation. The turn is named by the assistant message it
    // will write, which the key already fixes (`derive_message_ids`); a retried send of a running
    // turn finds that id taken and is refused without touching the live turn's token (spec 068 R1).
    let db = state.database()?;
    let cancel_token = CancellationToken::new();
    let turn_id = derive_message_ids(&turn.idempotency_key).1;
    // Reserve cancellation before the first await, including DB staging.
    let permit = chat.begin_turn(turn_id, turn.thread_id, cancel_token.clone());

    // Dedup against any prior send sharing this idempotencyKey before
    // minting anything new (contract §send_message). This only guards
    // the frontend retrying its own uncertain `invoke()` call — it
    // never resumes a generation that failed after acceptance.
    let dedup_key = turn.idempotency_key.clone();
    let dedup_thread_id = turn.thread_id;
    let dedup_content = turn.content.clone();
    let decision = db
        .read(move |r| resolve_idempotent_send(r, &dedup_key, dedup_thread_id, &dedup_content))
        .await?;

    match decision {
        IdempotentSend::Mismatch => {
            return Err(HaexError::IdempotencyKeyConflict);
        }
        IdempotentSend::Duplicate {
            thread_id,
            user_message_id,
            assistant_message_id,
        } => {
            return Ok(SendMessageResult {
                thread_id,
                user_message_id,
                assistant_message_id,
                excluded_attachments: Vec::new(),
            });
        }
        IdempotentSend::Fresh { .. } => {}
    }

    let permit = permit?;
    // The model of this conversation, not whatever another conversation made the open one meanwhile
    // (spec 068 T012).
    let session =
        crate::chat::turn_model::session_for_turn(app, &state, &chat, turn.thread_id).await?;
    chat.turns.set_model(turn_id, &session.model_id);
    // A delegate runs its own agent loop: a message sent into its turn waits for the next one
    // (spec 072 FR-102).
    chat.turns
        .set_injectable(turn_id, session.adapter.injectable());
    // A model the active agent profile does not offer is not usable (spec 083 FR-006b); nothing is
    // stored for a turn that is refused here. A model of an Abo-Agent's provider is a model like
    // any other (PR J, FR-027).
    let model = session.model_id.clone();
    let available = db
        .read(move |q| crate::agent_profiles::resolve::model_available(q, &model))
        .await?;
    if !available {
        return Err(HaexError::InvalidInput {
            reason: "chat.error.modelNotInProfile".into(),
        });
    }

    let persisted = persist_send(&db, &turn, &session).await?;

    let (thread_id, user_message_id, assistant_message_id) = match persisted {
        PersistedSend::Mismatch => {
            return Err(HaexError::IdempotencyKeyConflict);
        }
        PersistedSend::UnknownThread { thread_id } => {
            return Err(HaexError::NotFound {
                name: thread_id.to_string(),
            });
        }
        PersistedSend::Duplicate {
            thread_id,
            user_message_id,
            assistant_message_id,
        } => {
            return Ok(SendMessageResult {
                thread_id,
                user_message_id,
                assistant_message_id,
                excluded_attachments: Vec::new(),
            });
        }
        PersistedSend::Fresh {
            thread_id,
            user_message_id,
            assistant_message_id,
        } => (thread_id, user_message_id, assistant_message_id),
    };

    // A conversation this send created is named now, so its turn can be found by it. A second
    // send may have reserved the newly visible thread while this one was being persisted; keep one
    // active turn per conversation and remove only this send's staged message on that conflict.
    let is_new_thread = turn.thread_id.is_none();
    if chat.turns.set_thread(turn_id, thread_id).is_err() {
        cleanup_staged_send(db.clone(), user_message_id, thread_id, is_new_thread).await?;
        return Err(HaexError::InvalidInput {
            reason: "a turn of this conversation is already running".into(),
        });
    }

    // A newly persisted user message lets the built-in agent begin a new browser session after
    // the user stopped its last one (spec 065 FR-016). Do not resume on an idempotent retry or a
    // message that failed before it was accepted.
    if let Some(sessions) = app.try_state::<crate::agent_browser::sessions::BrowserSessions>() {
        sessions.resume(&crate::caller::Caller::BuiltinAgent);
    }

    // The thread and user message were persisted atomically above. Sending no longer writes
    // `chat.last_active_model_id`: only a pick in the model menu does (`select_model`, spec 002
    // FR-009 as amended 2026-11-02), so continuing a session with its own model does not change
    // what a new session starts with.
    // Build the request from full history + the just-inserted user turn.
    let capabilities_model_id = session.model_id.clone();
    let (history, model_capabilities) = db
        .read(move |r| {
            let msgs = msg_store::list_messages(r, thread_id)?;
            // The selected model's cached capabilities, read in this same
            // blocking lookup (spec 012): one snapshot drives reasoning,
            // the validated option and the serializer.
            let capabilities = models_store::get_model(r, &capabilities_model_id)?
                .and_then(|row| row.capabilities);
            Ok((msgs, capabilities))
        })
        .await?;

    // For api_key models the adapter needs the raw remote id, not the
    // composite one — split it off here so the adapter stays vendor-
    // scoped and does not know about haex-vault's composite scheme.
    let request_model_id = session
        .model_id
        .split_once(':')
        .map(|(_, remote)| remote.to_string())
        .unwrap_or_else(|| session.model_id.clone());
    // The person comes first: a check of the model's tool use must not make the answer wait.
    chat.cancel_tool_check();
    let FirstStepOffer {
        tool_availability,
        routes,
        memory_level,
        memory_block,
        tools,
        extensions_overview,
    } = first_step_offer(
        &chat,
        &db,
        &session,
        model_capabilities.as_ref(),
        &request_model_id,
        &history,
        user_message_id,
        &turn.content,
        thread_id,
    )
    .await;
    let reasoning_requested =
        reasoning_requested_for(model_capabilities.as_ref(), &request_model_id, &tools);
    let reasoning_option =
        validated_reasoning_option(model_capabilities.as_ref(), turn.reasoning_option.clone());

    // Re-read each attachment fresh at send time (FR-018) rather than
    // trusting the earlier `inspect_attachment` check — a file can vanish
    // or change in between. The selected model's cached capability snapshot
    // is checked here too, because the model may have changed since inspect.
    // A failure or unsupported kind excludes just that one attachment
    // (reported back via `excluded_attachments`) instead of failing the whole
    // send.
    let attachment_paths = turn.attachments;
    let attachment_capabilities = model_capabilities.clone();
    let opener = app.clone();
    let (read_attachments, excluded_attachments) =
        tauri::async_runtime::spawn_blocking(move || {
            crate::chat::attachments::read_usable(
                &opener,
                &attachment_paths,
                attachment_capabilities.as_ref(),
            )
        })
        .await
        .map_err(|e| HaexError::CrdtInit {
            reason: format!("attachment read join: {e}"),
        })?;

    // Recover older foreign-content marks before the model sees the history.
    if !is_new_thread && session.provider_kind != ProviderKind::CliDelegate {
        if let Err(error) = crate::agent_memory::foreign::recover_mark(
            &db,
            &chat.tool_registry,
            thread_id,
            &history,
        )
        .await
        {
            if let Err(cleanup_error) =
                cleanup_staged_send(db.clone(), user_message_id, thread_id, is_new_thread).await
            {
                return Err(HaexError::CrdtInit {
                    reason: format!("memory foreign mark recovery: {error}; {cleanup_error}"),
                });
            }
            return Err(error);
        }
    }
    let mut history = history;
    let excluded = crate::agent_memory::gate::excluded_calls(&history, memory_level);
    history.retain(|row| !crate::agent_memory::gate::excluded_row(row, &excluded));
    let mut messages = history_to_messages(&history);
    if let Some(current_turn_message) = messages.last_mut() {
        current_turn_message.attachments = read_attachments;
    }

    // The language the agent answers in (spec 066 FR-002a): a spoken turn brings the language its
    // conversation is held in, a typed one takes the interface language. Without one the model
    // follows the user, so a failed read must not stop the turn.
    let reply_language = match turn.reply_language {
        Some(language) => Some(language),
        None => db.read(|r| read_typed(r)).await.unwrap_or_else(|error| {
            log::warn!("chat: could not read the reply language: {error}");
            None
        }),
    };
    let (autonomy_mode, autonomy_deny) = if session.provider_kind == ProviderKind::CliDelegate {
        let model = session.model_id.clone();
        let rights = db
            .read(move |q| crate::agent_profiles::resolve::delegate_rights(q, &model))
            .await?;
        (rights.autonomy, rights.deny.into_iter().collect())
    } else {
        (AutonomyMode::Standard, Vec::new())
    };
    let clock = Clock::now(turn.utc_offset_minutes.unwrap_or(0));
    let given = crate::chat::tools::prompt::with_memory(
        turn.system_prompt.as_deref(),
        memory_block.as_deref(),
    );
    let prompt_for = |tools: &[crate::adapters::types::ToolSpec]| {
        system_prompt_with(
            given.as_deref(),
            tools,
            Some(clock),
            reply_language,
            extensions_overview.as_deref(),
            routes,
        )
    };
    let system_prompt = prompt_for(&tools);
    // A first step that lacks the tool search (spec 087 research R6.3, amended 2026-11-11: every
    // offer of haex-vault's has it now) gets it with the next step, and the prompt that goes with it.
    let search_prompt = {
        let mut later = tools.clone();
        let added = !tools.is_empty()
            && with_search(
                &chat.tool_registry.lock().unwrap_or_else(|e| e.into_inner()),
                &mut later,
            );
        added.then(|| SearchPrompt {
            first: system_prompt.clone(),
            with_search: prompt_for(&later),
        })
    };
    let mut request = ChatRequest {
        sampling: Default::default(),
        model_id: request_model_id,
        thread_id: Some(thread_id),
        system_prompt,
        messages,
        reasoning_requested,
        max_new_tokens: turn.max_new_tokens,
        tools,
        // Only a `cli_delegate` session has an autonomy posture to apply; it is the right of the
        // agent profile of its model (spec 083 FR-030), never a value the window sends.
        autonomy_mode,
        autonomy_deny,
        reasoning_option,
        capabilities: model_capabilities,
    };

    // A conversation that has grown past the context of a small model is sent shortened, and summarised
    // where that is not enough (spec 086).
    if let Some(limit) = session.adapter.context_limit() {
        let request_model_id = request.model_id.clone();
        let reads = chat
            .tool_registry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read_only_names();
        let source = crate::chat::compact::Source {
            adapter: session.adapter.as_ref(),
            request_model_id: &request_model_id,
            model_id: &session.model_id,
            provider_id: session.provider_id,
            db: &db,
            thread_id,
            limit,
            reads: &reads,
            language: reply_language,
            cancel: &cancel_token,
            emit: &*turn.emit,
        };
        crate::chat::compact::prepare(&source, &mut request, &history).await;
    }

    let emit = turn.emit;
    let mut attempt = 0;
    let mut forward = |name: &'static str, payload: Value| emit(name, payload);
    let stream = match start_step_stream(
        &session,
        &chat,
        &request,
        &cancel_token,
        &mut attempt,
        thread_id,
        assistant_message_id,
        &mut forward,
    )
    .await
    {
        Ok(stream) => stream,
        Err(error) => {
            let (error, untrusted) = match error {
                StreamStartError::Cancelled => ("generation cancelled".to_string(), false),
                StreamStartError::Failed(reason) => (reason, false),
                StreamStartError::UntrustedCertificate(reason) => (reason, true),
            };
            if let Err(cleanup_error) =
                cleanup_staged_send(db.clone(), user_message_id, thread_id, is_new_thread).await
            {
                return Err(HaexError::CrdtInit {
                    reason: format!("adapter start: {error}; {cleanup_error}"),
                });
            }
            if untrusted {
                return Err(HaexError::UntrustedCertificate { reason: error });
            }
            return Err(HaexError::InvalidInput {
                reason: format!("adapter start: {error}"),
            });
        }
    };

    if let Ok(payload) = serde_json::to_value(ToolAvailabilityEvent {
        thread_id,
        state: tool_availability,
        delegate_kind: session
            .adapter
            .delegate_vendor()
            .map(crate::mcp_server::delegates::kind_of),
    }) {
        emit(EVENT_CHAT_TOOL_AVAILABILITY, payload);
    }

    let app_for_task = app.clone();
    let session_for_task = session.clone();
    let assistant_db = db.clone();

    let spawn_result = state.gate().spawn(async move {
        let _permit = permit;
        let chat_state = app_for_task.state::<ChatState>();
        let mut forward = |name: &'static str, payload: Value| emit(name, payload);
        run_turn(
            &assistant_db,
            &chat_state,
            &session_for_task,
            thread_id,
            user_message_id,
            assistant_message_id,
            request,
            search_prompt,
            stream,
            attempt,
            cancel_token,
            &mut forward,
        )
        .await;
    });
    if let Err(error) = spawn_result {
        if let Err(cleanup_error) =
            cleanup_staged_send(db, user_message_id, thread_id, is_new_thread).await
        {
            return Err(HaexError::CrdtInit {
                reason: format!("generation spawn rejected: {error}; {cleanup_error}"),
            });
        }
        return Err(error);
    }

    Ok(SendMessageResult {
        thread_id,
        user_message_id,
        assistant_message_id,
        excluded_attachments,
    })
}
