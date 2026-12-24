//! The shared implementation of loading a model for the chat's model selection and the other callers, with its load phases and superseding checks.

use super::super::events::emit_load_progress;
#[cfg(feature = "llm-llamacpp")]
use super::super::model_checks;
#[cfg(feature = "llm-llamacpp")]
use super::super::model_integrity::resolve_local_model_metadata;
use super::super::session::ChatState;
use super::super::tools::selftest::spawn_tool_use_check;
#[cfg(feature = "llm-llamacpp")]
use super::model_sources::{load_local_model_from_metadata, local_load_phase};
use super::{
    cancelled, load_api_key_model, publish_load_phase, resolve_display_name, resolve_provider_name,
    superseded, LoadIdentity, LoadMode, LoadOptions, LoadOutcome, LoadPhase, LoadedModelInfo,
};
use crate::error::{HaexError, Result};
use crate::locks::lock_or_recover;
use crate::state::AppState;
use std::sync::Arc;
#[cfg(feature = "llm-llamacpp")]
use tauri::Manager;
use tauri::{AppHandle, State};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Shared implementation for the chat's model selection and the activation of a local model.
/// The operation mutex is deliberately owned by the caller.
pub(crate) async fn load_model_inner(
    app: &AppHandle,
    state: &State<'_, AppState>,
    chat: &ChatState,
    model_id: &str,
    identity: LoadIdentity,
    cancel: Option<&CancellationToken>,
    options: LoadOptions,
) -> Result<LoadOutcome> {
    let LoadOptions {
        mode,
        integrity_override,
    } = options;
    #[cfg(not(feature = "llm-llamacpp"))]
    let _ = integrity_override;

    if mode == LoadMode::Activate && model_id.contains(':') {
        return Err(HaexError::InvalidInput {
            reason: "only a local model can be activated".into(),
        });
    }

    // Keep provider selection and publication ordered with connection edits and deletion. Without
    // this guard, a load that started before deletion could publish a cached adapter after the
    // delete path cleared the open session.
    let provider_update = if mode == LoadMode::Chat {
        model_id
            .split_once(':')
            .and_then(|(provider, _)| Uuid::parse_str(provider).ok())
            .map(|provider_id| chat.provider_connection_update_lock(provider_id))
    } else {
        None
    };
    let _provider_update = match provider_update {
        Some(update_lock) => Some(update_lock.lock_owned().await),
        None => None,
    };

    if cancelled(cancel) || superseded(chat, identity, mode) {
        return Ok(LoadOutcome::Cancelled);
    }
    let name = resolve_display_name(state, model_id)
        .await
        .unwrap_or_else(|| model_id.to_string());

    // The chat takes the engine of the active local model when it is in memory; when it is not,
    // the chat's own load puts it there (and keeps it there, like an activation does).
    let held = if mode == LoadMode::Chat && !model_id.contains(':') {
        chat.session_for_local_model(model_id)
    } else {
        None
    };
    let loads_local = !model_id.contains(':') && held.is_none();
    // The file the engine loads, for the checks of a new or changed model (spec 113).
    #[cfg(feature = "llm-llamacpp")]
    let mut loaded_path: Option<std::path::PathBuf> = None;
    #[cfg(feature = "llm-llamacpp")]
    let mut loaded_file_sha256: Option<String> = None;

    let session = if let Some((provider_id_str, _remote_id)) = model_id.split_once(':') {
        let provider_name = resolve_provider_name(state, provider_id_str).await;
        if !publish_load_phase(
            app,
            chat,
            LoadIdentity { ..identity },
            model_id,
            &name,
            LoadPhase::Connecting,
            provider_name,
        ) || cancelled(cancel)
        {
            return Ok(LoadOutcome::Cancelled);
        }
        // This path only performs bounded database/adapter setup. Await it
        // to completion so cancellation cannot drop a spawn_blocking DB read
        // while a Vault close is waiting to release its Arc.
        let delegate_chat_ctx = Some(super::super::delegate_context::delegate_chat_context(
            app, state, chat,
        )?);
        load_api_key_model(state, model_id, provider_id_str, delegate_chat_ctx).await?
    } else if let Some(held) = held {
        held
    } else {
        if mode == LoadMode::Chat
            && crate::chat::local_model::chosen_local_model(state)
                .await?
                .as_deref()
                != Some(model_id)
        {
            return Err(HaexError::InvalidInput {
                reason: "the local model is not active".into(),
            });
        }
        #[cfg(feature = "llm-llamacpp")]
        {
            let phase = local_load_phase();
            // A chat load that took over the status meanwhile is no reason to stop the activation.
            publish_load_phase(
                app,
                chat,
                LoadIdentity { ..identity },
                model_id,
                &name,
                phase,
                None,
            );
            if cancelled(cancel) {
                return Ok(LoadOutcome::Cancelled);
            }
            // Resolve all database metadata before entering the cancellable
            // model load. This guarantees that close never returns while a
            // detached spawn_blocking task still retains the database Arc.
            let metadata =
                resolve_local_model_metadata(app, state, model_id, integrity_override).await?;
            loaded_path = Some(metadata.0.clone());
            loaded_file_sha256 = metadata.1.clone();
            let future = load_local_model_from_metadata(model_id, metadata);
            match cancel {
                Some(cancel) => tokio::select! {
                    _ = cancel.cancelled() => return Ok(LoadOutcome::Cancelled),
                    result = future => result?,
                },
                None => future.await?,
            }
        }
        #[cfg(not(feature = "llm-llamacpp"))]
        {
            return Err(HaexError::InvalidInput {
                reason: "local inference is not enabled in this build".into(),
            });
        }
    };

    // A local model that is new or changed is checked before the chat is told it is ready (spec 113):
    // the load waits here, the status line says so, and "Skip" ends the wait.
    #[cfg(feature = "llm-llamacpp")]
    if loads_local {
        let path = loaded_path.as_deref();
        if let Some(pending) = model_checks::gate::pending(
            app,
            model_id,
            path,
            integrity_override,
            loaded_file_sha256.as_deref(),
        )
        .await
        {
            let skip = app
                .try_state::<model_checks::ModelCheckState>()
                .map(|state| state.begin())
                .unwrap_or_default();
            publish_load_phase(
                app,
                chat,
                identity,
                model_id,
                &name,
                LoadPhase::Checking,
                None,
            );
            model_checks::gate::run(app, model_id, pending, Arc::clone(&session.adapter), skip)
                .await;
        }
    }

    if cancelled(cancel) || superseded(chat, identity, mode) {
        return Ok(LoadOutcome::Cancelled);
    }

    // A local model nobody knows anything about is checked in the background (spec 032 FR-018b),
    // once, when it is loaded.
    let local_adapter = loads_local.then(|| Arc::clone(&session.adapter));

    let info = LoadedModelInfo {
        model_id: session.model_id.clone(),
        name,
        tokenizer_repo: session.tokenizer_repo.clone(),
        context_window: session.context_window,
        engine: session.engine,
        placement: session.adapter.placement_info(),
        injectable: session.adapter.injectable(),
    };
    // Publish the session and its Ready status atomically against vault close. The final
    // cancellation check above is advisory; close can start immediately after it.
    let published = chat.publish_model_ready_with(
        identity.vault_generation,
        identity.load_id,
        // See `superseded`: a chat load does not replace an activation.
        mode == LoadMode::Activate,
        info.model_id.clone(),
        info.name.clone(),
        || {
            let mut retired = Vec::new();
            match mode {
                LoadMode::Chat => {
                    if loads_local {
                        // The model is in memory now: the active local model is this one, as after an
                        // activation. Before the chat's session is set, so the session survives it.
                        chat.cancel_tool_check();
                        let (previous, ended) =
                            chat.replace_local_model_deferred(Some(session.clone()));
                        retired.extend(previous);
                        retired.extend(ended);
                    }
                    if let Some(previous) = lock_or_recover(&chat.session).replace(session) {
                        retired.push(previous);
                    }
                }
                LoadMode::Activate => {
                    // Another local model becomes active only when this load can still be published.
                    chat.cancel_tool_check();
                    let (previous, ended) = chat.replace_local_model_deferred(Some(session));
                    retired.extend(previous);
                    retired.extend(ended);
                }
            }
            (
                local_adapter.as_ref().map(|_| chat.begin_tool_check()),
                retired,
            )
        },
    );
    let Some(((tool_check, retired), ready)) = published else {
        return Ok(LoadOutcome::Cancelled);
    };
    drop(retired);
    if ready {
        emit_load_progress(
            app,
            identity.vault_generation,
            identity.load_id,
            model_id,
            &info.name,
            LoadPhase::Ready,
            None,
        );
    }
    if let (Some(adapter), Some(token)) = (local_adapter, tool_check) {
        spawn_tool_use_check(app, info.model_id.clone(), adapter, token);
    }
    Ok(LoadOutcome::Loaded(info))
}
