//! Where a loaded model comes from: a provider's remote model or an installed local one, and the phase a local load reports.

#[cfg(feature = "llm-llamacpp")]
use super::super::model_integrity::{resolve_local_model_metadata, LocalModelMetadata};
use super::super::session::ActiveSession;
#[cfg(feature = "llm-llamacpp")]
use super::LoadPhase;
use crate::error::{HaexError, Result};
use crate::providers::build_adapter;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::{models as models_store, providers as providers_store};
use std::sync::Arc;
#[cfg(feature = "llm-llamacpp")]
use tauri::AppHandle;
use tauri::State;
use uuid::Uuid;

/// Returns the provider's display name for a `<provider_uuid>:...`
/// composite id. Best-effort — `None` when the row is missing.
pub(super) async fn resolve_provider_name(
    state: &State<'_, AppState>,
    provider_id_str: &str,
) -> Option<String> {
    let provider_id = Uuid::parse_str(provider_id_str).ok()?;
    let db = active_database(state).ok()?;
    db.read(move |r| {
        Ok(providers_store::get_provider(r, provider_id)?.map(|p| p.shown_name().to_owned()))
    })
    .await
    .ok()?
}

/// Picks the load-phase for a local model.
///
/// Heuristic: on a CUDA build without an existing NV compute cache we
/// emit `cuda-jit-warmup` (the ~30 s kernel-JIT window per Etappe-0
/// finding #4). On CPU/Metal builds we always emit `loading` — no
/// comparable warmup exists there (spec 002 §FR-015c).
#[cfg(feature = "llm-llamacpp")]
pub(super) fn local_load_phase() -> LoadPhase {
    #[cfg(feature = "llm-llamacpp-cuda")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let cache = std::path::PathBuf::from(home).join(".nv/ComputeCache");
            let has_cache = std::fs::read_dir(&cache)
                .map(|mut it| it.next().is_some())
                .unwrap_or(false);
            if !has_cache {
                return LoadPhase::CudaJitWarmup;
            }
        } else {
            // No HOME → we cannot tell. Prefer the warmup label so the
            // user is not surprised by a long first-load without an
            // explanation.
            return LoadPhase::CudaJitWarmup;
        }
    }
    LoadPhase::Loading
}

/// Resolves a provider-qualified model id and builds its remote adapter session.
///
/// `delegate_chat_ctx` is only actually needed for a `cli_delegate`
/// provider — it becomes that adapter's live approval-bridge handles
/// (spec 007-cli-delegate data-model.md "Signatur-Änderung"); an
/// `api_key` provider's `build_adapter` branch ignores it. Pass `None`
/// from a call site that only checks whether a model *would* load
/// (`default_model.rs`'s loadability scan never calls `stream_chat`).
pub(crate) async fn load_api_key_model(
    state: &State<'_, AppState>,
    composite_id: &str,
    provider_id_str: &str,
    delegate_chat_ctx: Option<crate::adapters::cli_delegate::DelegateChatContext>,
) -> Result<ActiveSession> {
    load_api_key_model_inner(
        state,
        composite_id,
        provider_id_str,
        delegate_chat_ctx,
        false,
    )
    .await
}

/// Refreshes an already-open provider model from the current provider connection even when a
/// connection refresh no longer lists that model in the local catalog.
pub(crate) async fn refresh_open_provider_model(
    state: &State<'_, AppState>,
    composite_id: &str,
    provider_id_str: &str,
    delegate_chat_ctx: Option<crate::adapters::cli_delegate::DelegateChatContext>,
) -> Result<ActiveSession> {
    load_api_key_model_inner(
        state,
        composite_id,
        provider_id_str,
        delegate_chat_ctx,
        true,
    )
    .await
}

async fn load_api_key_model_inner(
    state: &State<'_, AppState>,
    composite_id: &str,
    provider_id_str: &str,
    delegate_chat_ctx: Option<crate::adapters::cli_delegate::DelegateChatContext>,
    allow_missing_api_key_model: bool,
) -> Result<ActiveSession> {
    let provider_id = Uuid::parse_str(provider_id_str).map_err(|_| HaexError::InvalidInput {
        reason: format!("bad composite model id: {composite_id}"),
    })?;
    let db = active_database(state)?;
    let id_owned = composite_id.to_string();
    let (provider, row) = db
        .read(move |r| {
            let provider = providers_store::get_provider(r, provider_id)?.ok_or_else(|| {
                haex_crdt::Error::from(haex_crdt::rusqlite::Error::QueryReturnedNoRows)
            })?;
            let row = models_store::get_model(r, &id_owned)?;
            Ok((provider, row))
        })
        .await
        .map_err(|_| HaexError::ModelNotFound {
            id: composite_id.to_string(),
        })?;
    // A provider that is switched off is not started or contacted (spec 121 FR-013); its models are
    // not offered, so a thread that still names one is told it is gone until the switch is on again.
    // A subscription that was signed out has no connection to start (spec 121 FR-010).
    if !provider.is_usable() {
        return Err(HaexError::ModelNotFound {
            id: composite_id.to_string(),
        });
    }
    let legacy_codex_id = format!(
        "{provider_id}:{}",
        crate::adapters::cli_delegate::LEGACY_MODEL_ID
    );
    let is_legacy_codex = row.is_none()
        && composite_id == legacy_codex_id
        && provider.kind == crate::storage::providers::ProviderKind::CliDelegate
        && provider.adapter.as_deref() == Some("codex");
    let is_open_api_key_model = allow_missing_api_key_model
        && provider.kind == crate::storage::providers::ProviderKind::ApiKey;
    if row.is_none() && !is_legacy_codex && !is_open_api_key_model {
        return Err(HaexError::ModelNotFound {
            id: composite_id.to_string(),
        });
    }

    let provider = crate::providers::repair_legacy_adapter(&db, &provider).await?;
    let provider_kind = provider.kind;
    let adapter = build_adapter(&provider, delegate_chat_ctx)?;
    Ok(ActiveSession {
        model_id: composite_id.to_string(),
        provider_id: Some(provider_id),
        provider_kind,
        adapter: Arc::from(adapter),
        tokenizer_repo: String::new(),
        context_window: row.and_then(|row| row.context_window),
        engine: None,
    })
}

/// Loads an installed local model and wraps it in an adapter-backed session.
///
/// Resolves the on-disk file via [`paths::canonical_model_file`] rather
/// than a persisted `relative_path` — the filesystem is authoritative
/// for what is installed (spec 002 §"Installed model"). Metadata
/// (`context_window`, `tokenizer_repo`) still comes from the
/// synchronised `models` catalog row.
///
/// `integrity_override` is `true` only for the explicit
/// `activate_local_model_with_integrity_override` path (contracts/tauri-commands.md
/// §"load_model und lokale Integritätsprüfung"): it skips the blocking
/// hash comparison and marks the row `untrusted` instead of `verified`,
/// but never skips the file-existence check and never rewrites
/// `file_sha256` — only a successful download/update/import may do that
/// (research.md Entscheidung 6).
#[cfg(feature = "llm-llamacpp")]
pub(super) async fn load_local_model_from_metadata(
    model_id: &str,
    (path, _verified_sha256, context_window, tokenizer_repo, drafter, setting): LocalModelMetadata,
) -> Result<ActiveSession> {
    // The engine follows from the file's own architecture (spec 070); a model no compiled engine
    // loads fails here with a message, not inside the engine.
    let (adapter, engine) = crate::llm::engine::load_local(
        &path,
        crate::llm::engine::LoadRequest {
            context_window: context_window.and_then(|n| u32::try_from(n).ok()),
            drafter: drafter.as_deref(),
            choice: setting.choice(),
            cache: setting.cache,
        },
    )
    .await
    .map_err(|e| HaexError::ModelDownload {
        reason: format!("local model load: {e}"),
    })?;

    Ok(ActiveSession {
        model_id: model_id.to_string(),
        provider_id: None,
        provider_kind: crate::storage::providers::ProviderKind::Local,
        adapter,
        tokenizer_repo,
        context_window,
        engine: Some(engine.name()),
    })
}

/// Loads an installed local model into a session of its own, apart from the chat's: the model of a
/// job that does not take the chat's place (spec 055 FR-033). Runs the same integrity check as a
/// load in the chat.
#[cfg(feature = "llm-llamacpp")]
pub(crate) async fn load_local_session(
    app: &AppHandle,
    state: &State<'_, AppState>,
    model_id: &str,
) -> Result<ActiveSession> {
    let metadata = resolve_local_model_metadata(app, state, model_id, false).await?;
    load_local_model_from_metadata(model_id, metadata).await
}
