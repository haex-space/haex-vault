//! Tauri commands for downloading, importing and managing local GGUFs.
//!
//! Every download command emits a `model-download-progress` event with
//! `{ modelId, bytesDownloaded, bytesTotal }` while the transfer runs
//! and a `model-download-complete` event on success. Errors surface
//! through the command return value; there is no "error" event.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::catalog;
use crate::error::{HaexError, Result};
use crate::model_capabilities::ModelCapabilities;
use crate::state::AppState;
use crate::storage::models::{IntegrityStatus, ModelRow, SourceKind};

use super::cancel::DownloadRegistry;
use super::huggingface;

mod huggingface_commands;
mod installation;
mod installed_models;
mod timestamps;

pub use huggingface_commands::{
    __cmd__check_huggingface_model_updates, __cmd__get_huggingface_model_details,
    __cmd__install_huggingface_update, __cmd__preview_huggingface_install,
    __cmd__search_huggingface_models, __tauri_command_name_check_huggingface_model_updates,
    __tauri_command_name_get_huggingface_model_details,
    __tauri_command_name_install_huggingface_update,
    __tauri_command_name_preview_huggingface_install,
    __tauri_command_name_search_huggingface_models, check_huggingface_model_updates,
    get_huggingface_model_details, install_huggingface_update, preview_huggingface_install,
    search_huggingface_models,
};
use installation::{
    download_from_hf_inner, error_kind_str, register_downloaded, staging_path, PinnedFile,
    RegisterDownloadedArgs,
};
#[cfg(test)]
use installed_models::scan_installed_slug_dirs;
pub use installed_models::{
    __cmd__delete_installed_model, __cmd__import_model_from_file, __cmd__list_installed_models,
    __tauri_command_name_delete_installed_model, __tauri_command_name_import_model_from_file,
    __tauri_command_name_list_installed_models, delete_installed_model, import_model_from_file,
    list_installed_models,
};
use timestamps::{iso8601_now, now_ms};

pub(crate) const EVENT_PROGRESS: &str = "model-download-progress";
const EVENT_COMPLETE: &str = "model-download-complete";

/// Payload for the frontend: joins the model row and the local file
/// info when present.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledModelPayload {
    pub id: String,
    pub name: String,
    pub provider_id: String,
    pub context_window: Option<i64>,
    pub relative_path: String,
    pub size_bytes: i64,
    pub source_kind: SourceKind,
    pub hf_repo: Option<String>,
    pub hf_filename: Option<String>,
    pub hf_revision: Option<String>,
    pub hf_revision_ref: Option<String>,
    pub file_sha256: Option<String>,
    pub integrity_status: IntegrityStatus,
    /// What this model supports (spec 012); `None` means not determined.
    pub capabilities: Option<ModelCapabilities>,
}

impl InstalledModelPayload {
    /// Projects the vault row and file metadata into the shared frontend payload.
    fn from_row(row: ModelRow, relative_path: String, size_bytes: i64) -> Self {
        Self {
            id: row.id,
            name: row.name,
            provider_id: row.provider_id.to_string(),
            context_window: row.context_window,
            relative_path,
            size_bytes,
            source_kind: row.source_kind,
            hf_repo: row.hf_repo,
            hf_filename: row.hf_filename,
            hf_revision: row.hf_revision,
            hf_revision_ref: row.hf_revision_ref,
            file_sha256: row.file_sha256,
            integrity_status: row.integrity_status,
            capabilities: row.capabilities,
        }
    }
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProgressEvent {
    pub(crate) model_id: String,
    pub(crate) bytes_downloaded: u64,
    pub(crate) bytes_total: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadFromHfArgs {
    /// Stable id under which this model is stored. For the free HF flow
    /// this must equal `huggingface::derive_model_id(hf_repo, hf_filename)`
    /// — see [`download_model_from_hf`]. Catalog installs keep their
    /// curated id instead (data-model.md).
    pub id: String,
    pub name: String,
    pub hf_repo: String,
    pub hf_filename: String,
    /// Commit SHA resolved before this call — never a mutable ref.
    pub hf_revision: String,
    /// Optional tracked branch/tag for later update checks.
    pub hf_revision_ref: Option<String>,
    pub tokenizer_repo: String,
    pub context_window: Option<i64>,
    /// Required `true` to proceed when the file classifies as `TooBig`.
    pub force_too_big: Option<bool>,
    /// Forces a fresh source download for an explicit integrity repair,
    /// even when repository, filename and revision match the installed row.
    pub force_repair: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportModelArgs {
    pub id: String,
    pub name: String,
    /// The choice of the open dialog (spec 043: a path or a provider address).
    pub source_path: crate::files::PickedFile,
    pub tokenizer_repo: String,
    pub context_window: Option<i64>,
    /// The GGUF filename inside the managed slug dir. Defaults to the
    /// source file's basename if not given.
    pub filename: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewHuggingFaceInstallArgs {
    pub repo_id: String,
    pub filename: String,
    pub revision: Option<String>,
    pub tokenizer_repo: Option<String>,
    pub context_window: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HuggingFaceUpdateStatusPayload {
    pub model_id: String,
    pub repo_id: String,
    pub revision_ref: String,
    pub installed_revision: String,
    pub latest_revision: Option<String>,
    pub update_available: bool,
    pub checked_at: String,
    pub error_code: Option<String>,
}

/// Downloads a model from the built-in catalog. Reuses the shared HF
/// download/registration path so catalog and free installs cannot drift.
/// The file comes from the entry's pinned commit, never from `main`, and
/// is installed only with the pinned size and hash (DEPS-1 of #1336); asking
/// HuggingFace for the commit first fails early when it is gone. Hardware fit
/// is informational only for curated entries (plan §"Lokale Inferenz":
/// "Hardware-Info ist Information, kein Gate"), so the `TooBig`
/// confirmation gate does not apply here.
#[tauri::command]
pub async fn download_model_from_catalog(
    app: AppHandle,
    state: State<'_, AppState>,
    downloads: State<'_, DownloadRegistry>,
    catalog_id: String,
) -> Result<InstalledModelPayload> {
    let entry =
        catalog::get(&catalog_id)
            .cloned()
            .ok_or_else(|| HaexError::CatalogEntryNotFound {
                id: catalog_id.clone(),
            })?;
    let hf = huggingface::HfClient::production()?;
    let resolved =
        huggingface::resolve_revision(&hf, &entry.hf_repo, Some(&entry.hf_revision)).await?;
    let pinned = PinnedFile {
        size_bytes: entry.size_bytes,
        sha256: entry.sha256,
    };
    let args = DownloadFromHfArgs {
        id: entry.id.clone(),
        name: entry.name.clone(),
        hf_repo: entry.hf_repo,
        hf_filename: entry.hf_filename,
        hf_revision: resolved.sha,
        hf_revision_ref: resolved.revision_ref,
        tokenizer_repo: entry.tokenizer_repo,
        context_window: Some(entry.context_window as i64),
        force_too_big: Some(true),
        force_repair: None,
    };
    download_from_hf_inner(
        app,
        state,
        downloads,
        args,
        SourceKind::Catalog,
        false,
        Some(pinned),
    )
    .await
}

/// Downloads a model from an arbitrary HuggingFace repo/filename pair
/// (the free discovery flow). `args.id` must be the deterministic id
/// derived from `(hfRepo, hfFilename)` — the same value
/// `preview_huggingface_install` returned — and `args.hfRevision` must
/// already be a resolved commit SHA. This is the trust boundary contract
/// point 1 in `contracts/tauri-commands.md`.
#[tauri::command]
pub async fn download_model_from_hf(
    app: AppHandle,
    state: State<'_, AppState>,
    downloads: State<'_, DownloadRegistry>,
    args: DownloadFromHfArgs,
) -> Result<InstalledModelPayload> {
    huggingface::validate_repo_id(&args.hf_repo)?;
    huggingface::validate_gguf_filename(&args.hf_filename)?;
    huggingface::validate_repo_id(&args.tokenizer_repo)?;
    if let Some(revision_ref) = args.hf_revision_ref.as_deref() {
        huggingface::validate_revision_ref(revision_ref)?;
    }
    if !huggingface::is_commit_sha(&args.hf_revision) {
        return Err(HaexError::InvalidInput {
            reason: "hfRevision must already be a resolved commit SHA".into(),
        });
    }
    let expected_id = huggingface::derive_model_id(&args.hf_repo, &args.hf_filename);
    if args.id != expected_id {
        return Err(HaexError::InvalidInput {
            reason: "id does not match the id derived from hfRepo/hfFilename".into(),
        });
    }
    download_from_hf_inner(
        app,
        state,
        downloads,
        args,
        SourceKind::Huggingface,
        true,
        None,
    )
    .await
}

/// Cancels the running download of `model_id` (catalog, HuggingFace or update): its partial file
/// is removed and the command that started it ends with `ModelDownloadCancelled`. `false` when no
/// download of that model runs.
#[tauri::command]
pub fn cancel_model_download(downloads: State<'_, DownloadRegistry>, model_id: String) -> bool {
    downloads.cancel(&model_id)
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
