//! Model-lifecycle Tauri commands: loading a remote or local model into
//! the active session (with the mandatory local integrity check),
//! unloading it, and reporting which one is active.
//!
//! Split out of `chat/commands.rs` (2026-09-15 review) — second of five
//! steps. See `chat/commands.rs`'s own history for the rest of the split
//! plan.

use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::locks::lock_or_recover;
use crate::providers::{build_adapter, repair_legacy_adapter};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::models as models_store;
use crate::storage::preferences::{self, PrefScope};
use crate::storage::providers::{self as providers_store, ProviderKind};

use super::commands::PREF_LAST_ACTIVE_MODEL;
use super::events::{emit_load_error, emit_load_progress};
use super::session::{ActiveSession, ChatState};

mod loader;
mod model_sources;

pub(crate) use loader::load_model_inner;
pub(crate) use model_sources::load_api_key_model;
#[cfg(feature = "llm-llamacpp")]
pub(crate) use model_sources::load_local_session;
use model_sources::resolve_provider_name;

/// Refreshes an already-open provider session from its current connection, even if a refresh no
/// longer lists that model. New selections still use `load_api_key_model` and require a catalog row.
pub(crate) async fn refresh_open_provider_model(
    state: &State<'_, AppState>,
    composite_id: &str,
    provider_id_str: &str,
    delegate_chat_ctx: Option<crate::adapters::cli_delegate::DelegateChatContext>,
) -> Result<ActiveSession> {
    match load_api_key_model(
        state,
        composite_id,
        provider_id_str,
        delegate_chat_ctx.clone(),
    )
    .await
    {
        Err(error @ HaexError::ModelNotFound { .. }) => {
            let provider_id =
                Uuid::parse_str(provider_id_str).map_err(|_| HaexError::InvalidInput {
                    reason: format!("bad composite model id: {composite_id}"),
                })?;
            let db = active_database(state)?;
            let provider = db
                .read(move |r| Ok(providers_store::get_provider(r, provider_id)?))
                .await?
                .ok_or(error)?;
            if provider.kind != ProviderKind::ApiKey || !provider.is_usable() {
                return Err(HaexError::ModelNotFound {
                    id: composite_id.to_owned(),
                });
            }
            let provider = repair_legacy_adapter(&db, &provider).await?;
            let provider_kind = provider.kind;
            let adapter = build_adapter(&provider, delegate_chat_ctx)?;
            Ok(ActiveSession {
                model_id: composite_id.to_owned(),
                provider_id: Some(provider_id),
                provider_kind,
                adapter: Arc::from(adapter),
                tokenizer_repo: String::new(),
                context_window: None,
                engine: None,
            })
        }
        result => result,
    }
}

/// Semantic phase of a model-load. See spec 002 §FR-015b + contracts.
/// Backend never emits localised strings; frontend translates via
/// `chat.loading.<phase>` (FR-020 i18n boundary).
// `CudaJitWarmup` is only constructed on CUDA builds —
// `dead_code` fires on default-feature builds. The variant is part of
// the wire contract (spec 002 §FR-015b), so silence the lint rather
// than hide the enum behind a cfg.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum LoadPhase {
    Connecting,
    Loading,
    CudaJitWarmup,
    /// The checks of a new or changed local model run (spec 113); the chat says so and offers "Skip".
    Checking,
    Ready,
}

/// Payload for `active_model_info` and `load_model`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedModelInfo {
    pub model_id: String,
    pub name: String,
    pub tokenizer_repo: String,
    pub context_window: Option<i64>,
    /// The local engine that runs the model (spec 070); absent for a remote model.
    pub engine: Option<&'static str>,
    /// Where a local model went and what its context is made of (spec 086); absent for a remote model.
    pub placement: Option<crate::adapters::PlacementInfo>,
    /// Whether a message sent while a turn runs can be put into that turn (spec 072 FR-102); `false`
    /// for a delegate, which runs its own agent loop. The window offers "Jetzt senden" only when it
    /// is true.
    pub injectable: bool,
}

/// What a load is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadMode {
    /// The model of the chat session: a provider's model, or the active local model, which the
    /// chat picks up when it is in memory and loads on first use when it is not. Another local
    /// model is refused: the settings activate it.
    Chat,
    /// The active local model: loaded into memory, apart from the chat's session. The settings
    /// do this; a chat load of the active model that is not in memory yet does it on the way.
    Activate,
}

/// How a load runs: what it is for, and whether the failed integrity check of a local model is
/// bypassed (only the explicit "load anyway" of the integrity dialog).
#[derive(Debug, Clone, Copy)]
pub(crate) struct LoadOptions {
    pub(crate) mode: LoadMode,
    pub(crate) integrity_override: bool,
}

impl LoadOptions {
    #[cfg(feature = "llm-llamacpp")]
    pub(crate) fn new(mode: LoadMode) -> Self {
        Self {
            mode,
            integrity_override: false,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct LoadIdentity {
    pub(crate) vault_generation: u64,
    pub(crate) load_id: u64,
}

pub(crate) enum LoadOutcome {
    Loaded(LoadedModelInfo),
    Cancelled,
}

impl LoadPhase {
    fn as_str(self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Loading => "loading",
            Self::CudaJitWarmup => "cuda-jit-warmup",
            Self::Checking => "checking",
            Self::Ready => "ready",
        }
    }
}

/// Whether a newer load or a closed vault has replaced this one. A chat load that starts while a
/// local model is being activated does not replace the activation: the two are apart, and the
/// active model stays loaded whatever the chat chooses; only a closed vault ends an activation.
fn superseded(chat: &ChatState, identity: LoadIdentity, mode: LoadMode) -> bool {
    match mode {
        LoadMode::Chat => !chat.is_current_load(identity.vault_generation, identity.load_id),
        LoadMode::Activate => chat.vault_generation() != identity.vault_generation,
    }
}

fn cancelled(cancel: Option<&CancellationToken>) -> bool {
    cancel.is_some_and(CancellationToken::is_cancelled)
}

fn publish_load_phase(
    app: &AppHandle,
    chat: &ChatState,
    identity: LoadIdentity,
    model_id: &str,
    model_name: &str,
    phase: LoadPhase,
    provider_name: Option<String>,
) -> bool {
    if !chat.set_model_loading(
        identity.vault_generation,
        identity.load_id,
        model_id.to_string(),
        model_name.to_string(),
        phase.as_str().to_string(),
        provider_name.clone(),
    ) {
        return false;
    }
    emit_load_progress(
        app,
        identity.vault_generation,
        identity.load_id,
        model_id,
        model_name,
        phase,
        provider_name,
    );
    true
}

/// Loads the model of the chat session: a provider's model (`<provider_id>:<remote_id>`), or the
/// active local model, which the chat picks up when it is in memory and loads when it is not (the
/// first use of the model). A local model that is not active is refused: the settings activate it
/// ([`super::local_model::activate_local_model`]). If another model was the session's, it is
/// dropped first.
#[tauri::command]
pub async fn load_model(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
    model_id: String,
) -> Result<LoadedModelInfo> {
    load_model_command(app, state, chat, model_id, false, LoadMode::Chat).await
}

/// `select_model`: the person picks a model in the model menu. Loads it like [`load_model`] and,
/// once it is loaded, remembers it as the last picked model (`chat.last_active_model_id`), which a
/// new session starts with (spec 002 FR-009 as amended 2026-11-02). Only this pick counts: a
/// session that is continued with its own model, a retry, a download or the load of the active
/// local model do not change it. With `thread_id` (the session open in the window) the pick becomes that
/// session's model too; otherwise its older model would win again before the next message, typed
/// or spoken (operator 2026-11-06).
#[tauri::command]
pub async fn select_model(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
    model_id: String,
    thread_id: Option<Uuid>,
) -> Result<LoadedModelInfo> {
    // Reserve this conversation across the asynchronous load and persisted update. A plain busy
    // check races a send that starts immediately after it; other conversations remain available.
    let _thread_pick = thread_id
        .map(|thread| {
            chat.turns
                .reserve_model_pick(thread)
                .map_err(|_| HaexError::InvalidInput {
                    reason: "a turn of this conversation is still running".into(),
                })
        })
        .transpose()?;
    let vault_generation = chat.vault_generation();
    let load = |chat: State<'_, ChatState>| {
        load_model_command(
            app.clone(),
            state.clone(),
            chat,
            model_id.clone(),
            false,
            LoadMode::Chat,
        )
    };
    let info = match load(chat.clone()).await {
        Err(HaexError::InvalidInput { reason })
            if reason == "model load was cancelled"
                && chat.vault_generation() == vault_generation =>
        {
            // A load for another conversation can supersede this shared publication slot. Retry
            // the explicit pick once in the same vault so the user's choice gets the next slot.
            load(chat).await?
        }
        result => result?,
    };
    remember_picked_model(&state, model_id.clone()).await?;
    if let Some(thread_id) = thread_id {
        set_session_model(&state, thread_id, model_id).await?;
    }
    Ok(info)
}

/// Makes `model_id` the model of session `thread_id`; a provider model (`provider:model`) also
/// sets the session's provider.
async fn set_session_model(
    state: &State<'_, AppState>,
    thread_id: Uuid,
    model_id: String,
) -> Result<()> {
    let provider_id = model_id
        .split_once(':')
        .and_then(|(provider, _)| Uuid::parse_str(provider).ok());
    let db = active_database(state)?;
    db.write(move |tx| {
        crate::storage::chat_threads::set_thread_model(tx, thread_id, provider_id, &model_id)
            .and_then(|changed| {
                if changed == 1 {
                    Ok(())
                } else {
                    Err(haex_crdt::Error::consumer(
                        "the chat session is no longer available",
                    ))
                }
            })
    })
    .await?;
    Ok(())
}

/// Writes `model_id` as the last picked model of this device.
pub(crate) async fn remember_picked_model(
    state: &State<'_, AppState>,
    model_id: String,
) -> Result<()> {
    let db = active_database(state)?;
    let device = db.device_id();
    db.write(move |tx| {
        preferences::insert_or_update(
            tx,
            PrefScope::Device(device),
            PREF_LAST_ACTIVE_MODEL,
            &model_id,
        )
        .map(|_| ())
    })
    .await?;
    Ok(())
}

pub(super) async fn load_model_command(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
    model_id: String,
    integrity_override: bool,
    mode: LoadMode,
) -> Result<LoadedModelInfo> {
    // A provider's model or a local model in memory loads beside the running turns; an engine load
    // is alone (spec 068 T012, `model_lock`).
    let _operation = chat.acquire_for_load(&model_id, mode)?;
    let (vault_generation, load_id) = chat.begin_model_load();
    let identity = LoadIdentity {
        vault_generation,
        load_id,
    };
    let load = load_model_inner(
        &app,
        &state,
        &chat,
        &model_id,
        identity,
        None,
        LoadOptions {
            mode,
            integrity_override,
        },
    );
    match state.gate().run(load).await? {
        Ok(LoadOutcome::Loaded(info)) => Ok(info),
        Ok(LoadOutcome::Cancelled) => Err(HaexError::InvalidInput {
            reason: "model load was cancelled".into(),
        }),
        Err(error) => {
            chat.set_model_error(
                vault_generation,
                load_id,
                Some(model_id.clone()),
                None,
                "model_load_failed".into(),
            );
            emit_load_error(
                &app,
                vault_generation,
                load_id,
                Some(model_id),
                None,
                "model_load_failed",
            );
            Err(error)
        }
    }
}

/// Returns the cached display name for a model when its row can be read.
pub(crate) async fn resolve_display_name(
    state: &State<'_, AppState>,
    model_id: &str,
) -> Option<String> {
    let db = match active_database(state) {
        Ok(db) => db,
        Err(e) => {
            log::warn!("resolve_display_name: no active database for {model_id}: {e}");
            return None;
        }
    };
    let id_owned = model_id.to_string();
    let query = db
        .read(move |r| Ok(models_store::get_model(r, &id_owned)?.map(|r| r.name)))
        .await;
    // Both branches fall back to `None` (the caller then shows the raw
    // model id), but a failed read logs first: it is a real bug worth
    // noticing, not the same "this model just has no cached row" case a
    // plain lookup miss is.
    match query {
        Ok(name) => name,
        Err(e) => {
            log::warn!("resolve_display_name: db read failed for {model_id}: {e}");
            None
        }
    }
}

/// Introspection — `None` when no model is loaded. `name` is resolved the
/// same way `load_model_inner` resolves it (`resolve_display_name`), not
/// read off `ActiveSession` directly — that struct carries no display-name
/// field of its own, only `model_id`, so a naive read used to surface the
/// raw id (a `<provider-uuid>:<remote-id>` composite for `cli_delegate`
/// models) as the "name" instead.
///
/// Read-only, so it deliberately does not take the operation slot
/// (`ChatState::acquire_operation`): that slot is an exclusive try-lock for
/// loads, vault transitions and whole turns, so a reader holding it made two
/// overlapping reads — the chat page issues one from the load-status handler
/// and one from `initialize()` — reject each other, and made every read fail
/// while a turn was running.
#[tauri::command]
pub async fn active_model_info(
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
) -> Result<Option<LoadedModelInfo>> {
    let session = {
        let guard = lock_or_recover(&chat.session);
        guard.clone()
    };
    let Some(session) = session else {
        return Ok(None);
    };
    Ok(Some(describe(&state, session).await))
}

/// What the frontend shows of a loaded model; `name` is resolved like [`load_model_inner`] does.
pub(crate) async fn describe(
    state: &State<'_, AppState>,
    session: ActiveSession,
) -> LoadedModelInfo {
    let name = resolve_display_name(state, &session.model_id)
        .await
        .unwrap_or_else(|| session.model_id.clone());
    let placement = session.adapter.placement_info();
    let injectable = session.adapter.injectable();
    LoadedModelInfo {
        model_id: session.model_id,
        name,
        tokenizer_repo: session.tokenizer_repo,
        context_window: session.context_window,
        engine: session.engine,
        placement,
        injectable,
    }
}
