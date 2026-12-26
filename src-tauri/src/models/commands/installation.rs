//! The shared download path behind the download commands and the registration of a finished file: staging, publishing, rollback and the vault row.

use super::super::cancel::DownloadRegistry;
use super::super::{download, hash, huggingface, paths};
use super::{
    now_ms, DownloadFromHfArgs, InstalledModelPayload, ProgressEvent, EVENT_COMPLETE,
    EVENT_PROGRESS,
};
use crate::error::{HaexError, Result};
use crate::hardware::{self, classify, Fit, ModelFitInputs};
use crate::model_capabilities::ModelCapabilities;
use crate::providers::local::ensure_local_provider;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::models::{self as models_store, IntegrityStatus, ModelRow, SourceKind};
use crate::vault_gate::VaultDb;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// Shared implementation behind `download_model_from_catalog`,
/// `download_model_from_hf` and `install_huggingface_update`. Callers have
/// already validated `args`; this owns the publication lock, the
/// idempotent-source and slug-conflict checks, the optional `TooBig` gate,
/// the transfer, and registration. A `pinned` file is installed only with its size and hash.
pub(super) async fn download_from_hf_inner(
    app: AppHandle,
    state: State<'_, AppState>,
    downloads: State<'_, DownloadRegistry>,
    args: DownloadFromHfArgs,
    source_kind: SourceKind,
    enforce_too_big: bool,
    pinned: Option<PinnedFile>,
) -> Result<InstalledModelPayload> {
    // No chat operation lock: activating or chatting with another model goes on meanwhile (#837).
    // The publication lock keeps a second download or import of this model out, the vault gate
    // ends the transfer when the vault closes, and `db` is the vault this download started in.
    // From here on the person can cancel this download (`cancel_model_download`).
    let download_slot = downloads
        .try_begin(&args.id)
        .ok_or_else(|| HaexError::LocalDataBusy {
            kind_id: "models".into(),
            reason: "this model is already downloading or the models are being cleared".into(),
        })?;
    let db = active_database(&state)?;
    let _publication_lock =
        paths::acquire_model_publication_lock(&app, &args.id, &state.gate().token()).await?;

    let (scan_app, scan_id) = (app.clone(), args.id.clone());
    let existing = tauri::async_runtime::spawn_blocking(move || {
        paths::canonical_model_file(&scan_app, &scan_id)
    })
    .await
    .map_err(|e| HaexError::Io {
        reason: format!("model file scan task failed: {e}"),
    })??;
    if let Some(existing) = existing {
        if existing.filename != args.hf_filename {
            return Err(HaexError::InvalidInput {
                reason: format!(
                    "model slug '{}' already has finalized GGUF '{}'; cannot add '{}'",
                    args.id, existing.filename, args.hf_filename
                ),
            });
        }
        // Idempotent short-circuit (contract point 7): the exact same
        // source (repo + filename + revision) is already installed under
        // this id — skip the network round-trip entirely.
        let id_for_lookup = args.id.clone();
        let existing_row = db
            .read(move |r| models_store::get_model(r, &id_for_lookup))
            .await?;
        if let Some(row) = existing_row {
            let same_source = row.hf_repo.as_deref() == Some(args.hf_repo.as_str())
                && row.hf_filename.as_deref() == Some(args.hf_filename.as_str())
                && row.hf_revision.as_deref() == Some(args.hf_revision.as_str());
            if same_source && !args.force_repair.unwrap_or(false) {
                return Ok(InstalledModelPayload::from_row(
                    row,
                    existing.relative_path,
                    existing.size_bytes as i64,
                ));
            }
        }
    }

    if enforce_too_big && !args.force_too_big.unwrap_or(false) {
        let hf = huggingface::HfClient::production()?;
        if let Ok(Some(size_bytes)) =
            huggingface::lookup_file_size(&hf, &args.hf_repo, &args.hf_revision, &args.hf_filename)
                .await
        {
            let hw = hardware::probe_async().await;
            let fit = classify(
                &hw,
                ModelFitInputs {
                    file_size_bytes: size_bytes,
                    context_window: args.context_window.map(|c| c as u64),
                },
            );
            if fit == Fit::TooBig {
                return Err(HaexError::HardwareConfirmationRequired {
                    fit: "too_big".into(),
                });
            }
        }
    }

    let (path_app, path_id, path_file) = (app.clone(), args.id.clone(), args.hf_filename.clone());
    let destination = tauri::async_runtime::spawn_blocking(move || {
        paths::model_file_path(&path_app, &path_id, &path_file)
    })
    .await
    .map_err(|e| HaexError::Io {
        reason: format!("model folder task failed: {e}"),
    })??;
    let staging = staging_path(&destination);
    let relative = paths::relative_path(&args.id, &args.hf_filename)?;
    let url = huggingface::resolve_download_url(
        huggingface::DEFAULT_BASE_URL,
        &args.hf_repo,
        &args.hf_revision,
        &args.hf_filename,
    )?;

    // A cancel during the checks above ends the download before it starts.
    if download_slot.token().is_cancelled() {
        return Err(HaexError::ModelDownloadCancelled);
    }

    let app_for_progress = app.clone();
    let model_id_for_progress = args.id.clone();
    let staging_for_cleanup = staging.clone();

    let transfer = download::download_to_file(&url, staging, move |p| {
        let _ = app_for_progress.emit(
            EVENT_PROGRESS,
            ProgressEvent {
                model_id: model_id_for_progress.clone(),
                bytes_downloaded: p.bytes_downloaded,
                bytes_total: p.bytes_total,
            },
        );
    });
    // Cancelling drops the transfer, which stops the request; its partial file goes with it. The
    // installed file of an update stays as it was: the transfer only wrote to the staging path.
    let downloaded = tokio::select! {
        () = download_slot.token().cancelled() => {
            download::discard_partial(&staging_for_cleanup).await;
            return Err(HaexError::ModelDownloadCancelled);
        }
        result = state.gate().run(transfer) => {
            discard_on_error(result.and_then(|r| r), &staging_for_cleanup).await?
        }
    };

    let payload = register_downloaded(RegisterDownloadedArgs {
        db,
        id: args.id,
        name: args.name,
        relative,
        staged_path: downloaded.absolute_path,
        destination,
        size_bytes: downloaded.bytes_written as i64,
        context_window: args.context_window,
        tokenizer_repo: Some(args.tokenizer_repo),
        source_kind,
        hf_repo: Some(args.hf_repo),
        hf_filename: Some(args.hf_filename),
        hf_revision: Some(args.hf_revision),
        hf_revision_ref: args.hf_revision_ref,
        pinned,
    })
    .await?;

    let _ = app.emit(EVENT_COMPLETE, &payload);
    Ok(payload)
}

pub(super) struct RegisterDownloadedArgs {
    pub(super) db: VaultDb,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) relative: String,
    /// Absolute path of the fully written staging file. It is hashed before
    /// publication and is never visible to the local-model resolver.
    pub(super) staged_path: PathBuf,
    /// Canonical destination published only after hashing succeeds.
    pub(super) destination: PathBuf,
    pub(super) size_bytes: i64,
    pub(super) context_window: Option<i64>,
    pub(super) tokenizer_repo: Option<String>,
    pub(super) source_kind: SourceKind,
    pub(super) hf_repo: Option<String>,
    pub(super) hf_filename: Option<String>,
    pub(super) hf_revision: Option<String>,
    pub(super) hf_revision_ref: Option<String>,
    /// The size and hash the staged file must have; `None` takes whatever was downloaded or imported.
    pub(super) pinned: Option<PinnedFile>,
}

/// The exact file a catalog entry names (DEPS-1 of #1336), like a drafter's pin.
pub(super) struct PinnedFile {
    pub(super) size_bytes: u64,
    pub(super) sha256: String,
}

/// SHA-256 of the staged file. A `pinned` file of another size or hash is refused, as a drafter is at
/// load (`drafter::path_for_load`). Blocking: it hashes the file.
pub(super) fn verified_sha256(
    model_id: &str,
    path: &Path,
    pinned: Option<&PinnedFile>,
) -> Result<String> {
    if let Some(pin) = pinned {
        let size = std::fs::metadata(path)
            .map_err(|e| HaexError::ModelRegistrationFailed {
                reason: format!("size of {}: {e}", path.display()),
            })?
            .len();
        if size != pin.size_bytes {
            return Err(HaexError::ModelDownload {
                reason: format!(
                    "{model_id}: downloaded {size} bytes, the catalog names {}",
                    pin.size_bytes
                ),
            });
        }
    }
    let sha256 = hash::sha256_file(path).map_err(|e| HaexError::ModelRegistrationFailed {
        reason: format!("hash {}: {e}", path.display()),
    })?;
    match pinned {
        Some(pin) if pin.sha256 != sha256 => Err(HaexError::ModelIntegrityMismatch {
            model_id: model_id.to_owned(),
            expected_sha256: pin.sha256.clone(),
            actual_sha256: sha256,
        }),
        _ => Ok(sha256),
    }
}

/// Shared post-download / post-import work: hash the finalized file, then
/// `models` upsert + ensure local provider, in one vault write. The on-disk file is authoritative for "installed here" (spec 002
/// §"Installed model"); the caller has already written the finalised
/// before invoking this helper — `download::download_to_file` and
/// `import::copy_into_managed` both fully write the staging file first. The
/// staged file is hashed, then published with a rollback backup, and only
/// then registered. A database failure restores the previous file so a
/// failed update cannot leave new bytes paired with the old SHA.
pub(super) async fn register_downloaded(
    args: RegisterDownloadedArgs,
) -> Result<InstalledModelPayload> {
    let RegisterDownloadedArgs {
        db,
        id,
        name,
        relative,
        staged_path,
        destination,
        size_bytes,
        context_window,
        tokenizer_repo,
        source_kind,
        hf_repo,
        hf_filename,
        hf_revision,
        hf_revision_ref,
        pinned,
    } = args;

    let hash_path = staged_path.clone();
    let hash_id = id.clone();
    let hash_result = tauri::async_runtime::spawn_blocking(move || -> Result<String> {
        // Hashing runs on this blocking-pool thread alongside the DB
        // write it gates — never on the async executor (models::hash
        // doc comment).
        verified_sha256(&hash_id, &hash_path, pinned.as_ref())
    })
    .await
    .map_err(|e| HaexError::CrdtInit {
        reason: format!("register_downloaded hash join: {e}"),
    })?;

    let file_sha256 = match hash_result {
        Ok(hash) => hash,
        Err(error) => {
            let _ = tokio::fs::remove_file(&staged_path).await;
            return Err(error);
        }
    };

    let backup = match publish_staged_file(&staged_path, &destination).await {
        Ok(backup) => backup,
        Err(error) => {
            let _ = tokio::fs::remove_file(&staged_path).await;
            return Err(error);
        }
    };
    // A join failure comes back as an error here too, so it rolls the file back like any
    // other failed registration.
    let db_result = db
        .write(move |tx| {
            let provider_id = ensure_local_provider(tx)?;
            let m = ModelRow {
                id: id.clone(),
                provider_id,
                name: name.clone(),
                context_window,
                fetched_at: Some(now_ms()),
                tokenizer_repo,
                hf_repo: hf_repo.clone(),
                hf_filename: hf_filename.clone(),
                hf_revision: hf_revision.clone(),
                hf_revision_ref: hf_revision_ref.clone(),
                file_sha256: Some(file_sha256.clone()),
                integrity_status: IntegrityStatus::Verified,
                source_kind,
                // The one creation site every download/import path shares:
                // a local model has no provider to ask, so its record is
                // derived here (spec 012).
                capabilities: Some(ModelCapabilities::local(&id)),
            };
            models_store::upsert_model(tx, &m)?;
            Ok(InstalledModelPayload::from_row(m, relative, size_bytes))
        })
        .await;

    match db_result {
        Ok(payload) => {
            if let Some(backup) = backup {
                let _ = tokio::fs::remove_file(backup).await;
            }
            Ok(payload)
        }
        Err(error) => {
            rollback_published_file(&destination, backup).await?;
            Err(error)
        }
    }
}

/// Removes what a failed transfer left behind: a staging name is never used again, so no later
/// attempt would overwrite it.
async fn discard_on_error<T>(result: Result<T>, staging: &Path) -> Result<T> {
    if result.is_err() {
        download::discard_partial(staging).await;
    }
    result
}

pub(super) fn staging_path(destination: &std::path::Path) -> PathBuf {
    let filename = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("model.gguf");
    destination.with_file_name(format!(".{filename}.{}.staging", Uuid::new_v4()))
}

pub(super) async fn publish_staged_file(
    staged: &PathBuf,
    destination: &PathBuf,
) -> Result<Option<PathBuf>> {
    let backup = if tokio::fs::metadata(destination).await.is_ok() {
        let filename = destination
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("model.gguf");
        let backup = destination.with_file_name(format!(".{filename}.{}.backup", Uuid::new_v4()));
        tokio::fs::rename(destination, &backup).await.map_err(|e| {
            HaexError::ModelRegistrationFailed {
                reason: format!("backup {}: {e}", destination.display()),
            }
        })?;
        Some(backup)
    } else {
        None
    };

    if let Err(error) = tokio::fs::rename(staged, destination).await {
        if let Some(backup_path) = backup.as_ref() {
            let _ = tokio::fs::rename(backup_path, destination).await;
        }
        return Err(HaexError::ModelRegistrationFailed {
            reason: format!("publish {}: {error}", destination.display()),
        });
    }
    Ok(backup)
}

pub(super) async fn rollback_published_file(
    destination: &PathBuf,
    backup: Option<PathBuf>,
) -> Result<()> {
    let _ = tokio::fs::remove_file(destination).await;
    if let Some(backup) = backup {
        tokio::fs::rename(&backup, destination).await.map_err(|e| {
            HaexError::ModelRegistrationFailed {
                reason: format!("restore {}: {e}", destination.display()),
            }
        })?;
    }
    Ok(())
}

/// Extracts the `HaexError` serde tag (`"kind"`) as a machine-readable
/// error code for `HuggingFaceUpdateStatusPayload.errorCode`, reusing the
/// existing `#[serde(tag = "kind")]` encoding instead of a parallel match.
pub(super) fn error_kind_str(e: &HaexError) -> String {
    serde_json::to_value(e)
        .ok()
        .and_then(|v| v.get("kind").and_then(|k| k.as_str()).map(str::to_string))
        .unwrap_or_else(|| "Unknown".to_string())
}

#[cfg(test)]
#[path = "installation_tests.rs"]
mod tests;
