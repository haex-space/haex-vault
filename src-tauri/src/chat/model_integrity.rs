//! Canonical path resolution and integrity verification for local model loading.

use tauri::{AppHandle, State};

use crate::error::{HaexError, Result};
use crate::models::paths;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::models as models_store;

#[cfg(feature = "llm-llamacpp")]
pub(super) async fn resolve_local_model_metadata(
    app: &AppHandle,
    state: &State<'_, AppState>,
    model_id: &str,
    integrity_override: bool,
) -> Result<LocalModelMetadata> {
    let canonical =
        paths::canonical_model_file(app, model_id)?.ok_or_else(|| HaexError::ModelNotFound {
            id: model_id.to_string(),
        })?;

    let db = active_database(state)?;
    let id_owned = model_id.to_string();
    let row = db
        .read(move |r| {
            let row = models_store::get_model(r, &id_owned)?.ok_or_else(|| {
                haex_crdt::Error::from(haex_crdt::rusqlite::Error::QueryReturnedNoRows)
            })?;
            Ok(row)
        })
        .await
        .map_err(|_| HaexError::ModelNotFound {
            id: model_id.to_string(),
        })?;

    if integrity_override {
        // Persist the explicit safety decision before loading. If this
        // write fails, continuing would create a successful load that is
        // no longer visibly marked as untrusted.
        let db = active_database(state)?;
        let id_for_update = model_id.to_string();
        let status_update = db
            .write(move |tx| {
                models_store::set_integrity_status(
                    tx,
                    &id_for_update,
                    models_store::IntegrityStatus::Untrusted,
                )
            })
            .await
            .map_err(|e| HaexError::ModelIntegrityError {
                model_id: model_id.to_string(),
                reason: format!("persisting untrusted status: {e}"),
            })?;
        if status_update == 0 {
            return Err(HaexError::ModelIntegrityError {
                model_id: model_id.to_string(),
                reason: "model row disappeared while marking it untrusted".into(),
            });
        }
    } else {
        verify_local_model_integrity(
            app,
            state,
            model_id,
            &canonical.absolute_path,
            row.file_sha256.as_deref(),
        )
        .await?;
    }

    // Prefer the persisted `tokenizer_repo` (migration 0009 onwards).
    // The catalog fallback covers pre-0009 rows the lazy backfill in
    // `list_installed_models` has not yet touched.
    let tokenizer_repo = row
        .tokenizer_repo
        .or_else(|| crate::catalog::get(model_id).map(|e| e.tokenizer_repo.clone()))
        .ok_or_else(|| HaexError::InvalidInput {
            reason: format!("tokenizer_repo missing for model {model_id}"),
        })?;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let drafter = crate::models::drafter::for_load(paths::models_root(app)?, model_id).await;
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let drafter = None;
    // What this device's person chose for the model's context (spec 086); Auto while nothing is.
    let device = db.device_id();
    let setting_id = model_id.to_string();
    let setting = db
        .read(move |r| crate::models::context_setting::read(r, device, &setting_id))
        .await?;
    Ok((
        canonical.absolute_path,
        row.file_sha256,
        row.context_window,
        tokenizer_repo,
        drafter,
        setting,
    ))
}

/// Model file, context window, tokenizer repository, installed drafter and the context setting of this
/// device of a local model.
#[cfg(feature = "llm-llamacpp")]
pub(super) type LocalModelMetadata = (
    std::path::PathBuf,
    Option<String>,
    Option<i64>,
    String,
    Option<std::path::PathBuf>,
    crate::models::context_setting::ContextSetting,
);

/// Mandatory pre-load integrity gate for local models (contracts/
/// tauri-commands.md §"load_model und lokale Integritätsprüfung",
/// research.md Entscheidung 6). Recomputes the full SHA-256 of the
/// canonical file in a blocking task and compares it against
/// `models.file_sha256`. Only an exact match lets the normal load
/// proceed; every other outcome returns a structured error the frontend
/// renders as the integrity decision dialog (`load_untrusted` /
/// `repair_source` / `choose_other`).
#[cfg(feature = "llm-llamacpp")]
pub(super) async fn verify_local_model_integrity(
    app: &AppHandle,
    state: &State<'_, AppState>,
    model_id: &str,
    absolute_path: &std::path::Path,
    expected_sha256: Option<&str>,
) -> Result<()> {
    let Some(expected) = expected_sha256.filter(|s| crate::models::hash::is_valid_sha256_hex(s))
    else {
        return Err(HaexError::ModelIntegrityUnknown {
            model_id: model_id.to_string(),
            expected_sha256: expected_sha256.map(str::to_string),
        });
    };

    let path_owned = absolute_path.to_path_buf();
    let models_root = paths::models_root(app)?;
    let expected_owned = expected.to_string();
    let hash_result = tauri::async_runtime::spawn_blocking(move || {
        // An interrupted update left a backup: the row says which of the two files is the model.
        if let Err(error) =
            crate::models::backup::settle(&models_root, &path_owned, &expected_owned)
        {
            log::warn!("models: the backup of a model could not be settled: {error}");
        }
        crate::models::hash::sha256_file(&path_owned)
    })
    .await
    .map_err(|e| HaexError::ModelIntegrityError {
        model_id: model_id.to_string(),
        reason: format!("hashing task join: {e}"),
    })?;

    let actual = hash_result.map_err(|e| HaexError::ModelIntegrityError {
        model_id: model_id.to_string(),
        reason: e.to_string(),
    })?;

    if actual != expected {
        // Keep the persisted status aligned with the failed check. This is
        // best-effort because the mismatch itself must remain the reported
        // error and the expected file hash must never be rewritten here.
        if let Ok(db) = active_database(state) {
            let id_for_update = model_id.to_string();
            let _ = db
                .write(move |tx| {
                    models_store::set_integrity_status(
                        tx,
                        &id_for_update,
                        models_store::IntegrityStatus::Untrusted,
                    )
                })
                .await;
        }
        return Err(HaexError::ModelIntegrityMismatch {
            model_id: model_id.to_string(),
            expected_sha256: expected.to_string(),
            actual_sha256: actual,
        });
    }

    // Match — record the confirmation so the model list reflects the
    // latest check. Never touches `file_sha256` itself (Entscheidung 6).
    // Best-effort: a failure here must not turn a successful integrity
    // check into a blocked load.
    if let Ok(db) = active_database(state) {
        let id_for_update = model_id.to_string();
        let _ = db
            .write(move |tx| {
                models_store::set_integrity_status(
                    tx,
                    &id_for_update,
                    models_store::IntegrityStatus::Verified,
                )
            })
            .await;
    }
    Ok(())
}
