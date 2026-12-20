//! The commands that search Hugging Face, show a repository, preview an install, and check for and install updates of installed models.

use super::super::cancel::DownloadRegistry;
use super::super::huggingface;
use super::{
    download_from_hf_inner, error_kind_str, iso8601_now, DownloadFromHfArgs,
    HuggingFaceUpdateStatusPayload, InstalledModelPayload, PreviewHuggingFaceInstallArgs,
};
use crate::error::{HaexError, Result};
use crate::hardware::{self};
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::models::{self as models_store, ModelRow, SourceKind};
use tauri::{AppHandle, State};

/// `search_huggingface_models` (contracts/tauri-commands.md). Returns one page and the cursor of
/// the next; pass that back as `cursor` to continue. An omitted query lists the most downloaded
/// public GGUF chat models as the default discovery view.
#[tauri::command]
pub async fn search_huggingface_models(
    query: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
) -> Result<huggingface::HuggingFaceSearchPage> {
    let hf = huggingface::HfClient::production()?;
    huggingface::search_models(
        &hf,
        query.as_deref(),
        limit.map(|l| l as usize),
        cursor.as_deref(),
    )
    .await
}

/// `get_huggingface_model_details` (contracts/tauri-commands.md).
#[tauri::command]
pub async fn get_huggingface_model_details(
    repo_id: String,
    revision: Option<String>,
) -> Result<huggingface::HuggingFaceModelResult> {
    let hf = huggingface::HfClient::production()?;
    let hw = hardware::probe_async().await;
    huggingface::get_model_details(&hf, &hw, &repo_id, revision.as_deref()).await
}

/// `preview_huggingface_install` (contracts/tauri-commands.md). Read-only —
/// resolves the revision and classifies hardware fit, but never downloads
/// or persists anything.
#[tauri::command]
pub async fn preview_huggingface_install(
    args: PreviewHuggingFaceInstallArgs,
) -> Result<huggingface::InstallPreview> {
    let hf = huggingface::HfClient::production()?;
    let hw = hardware::probe_async().await;
    huggingface::preview_install(
        &hf,
        &hw,
        &args.repo_id,
        &args.filename,
        args.revision.as_deref(),
        args.tokenizer_repo.as_deref(),
        args.context_window.map(|c| c as u64),
    )
    .await
}

/// Installs the latest checked update for an already-installed free HF
/// model, reusing its stored repo/filename/tokenizer and the same atomic
/// download path under the *same* model id (data-model.md: "Ein Update
/// ersetzt die Datei unter derselben Modell-ID"). The hardware
/// confirmation gate does not re-apply — the operator already accepted
/// this model's size when it was first installed.
#[tauri::command]
pub async fn install_huggingface_update(
    app: AppHandle,
    state: State<'_, AppState>,
    downloads: State<'_, DownloadRegistry>,
    model_id: String,
) -> Result<InstalledModelPayload> {
    let db = active_database(&state)?;
    let id_for_lookup = model_id.clone();
    let row = db
        .read(move |r| models_store::get_model(r, &id_for_lookup))
        .await?
        .ok_or_else(|| HaexError::ModelNotFound {
            id: model_id.clone(),
        })?;

    if row.source_kind != SourceKind::Huggingface {
        return Err(HaexError::InvalidInput {
            reason: format!("{model_id} is not a free HuggingFace install"),
        });
    }
    let (Some(repo), Some(filename), Some(revision_ref), Some(tokenizer_repo)) = (
        row.hf_repo.clone(),
        row.hf_filename.clone(),
        row.hf_revision_ref.clone(),
        row.tokenizer_repo.clone(),
    ) else {
        return Err(HaexError::InvalidInput {
            reason: format!("{model_id} has no trackable HuggingFace revision ref"),
        });
    };

    let hf = huggingface::HfClient::production()?;
    let resolved = huggingface::resolve_revision(&hf, &repo, Some(&revision_ref)).await?;
    let args = DownloadFromHfArgs {
        id: model_id,
        name: row.name,
        hf_repo: repo,
        hf_filename: filename,
        hf_revision: resolved.sha,
        hf_revision_ref: resolved.revision_ref,
        tokenizer_repo,
        context_window: row.context_window,
        force_too_big: Some(true),
        force_repair: None,
    };
    download_from_hf_inner(
        app,
        state,
        downloads,
        args,
        SourceKind::Huggingface,
        false,
        None,
    )
    .await
}

/// `check_huggingface_model_updates` (contracts/tauri-commands.md). Only
/// installed HF models with a stored `hfRevisionRef` are checked — a
/// direct SHA pin has nothing to track. Per-model HTTP failures are
/// reported inline via `errorCode` and never touch local state.
#[tauri::command]
pub async fn check_huggingface_model_updates(
    state: State<'_, AppState>,
) -> Result<Vec<HuggingFaceUpdateStatusPayload>> {
    let db = active_database(&state)?;
    let rows = db.read(move |r| models_store::list_all_models(r)).await?;

    let trackable: Vec<ModelRow> = rows
        .into_iter()
        .filter(|r| {
            r.source_kind == SourceKind::Huggingface
                && r.hf_repo.is_some()
                && r.hf_revision_ref.is_some()
                && r.hf_revision.is_some()
        })
        .collect();

    let hf = huggingface::HfClient::production()?;
    let mut out = Vec::with_capacity(trackable.len());
    for row in trackable {
        let repo_id = row.hf_repo.expect("filtered above");
        let revision_ref = row.hf_revision_ref.expect("filtered above");
        let installed_revision = row.hf_revision.expect("filtered above");
        let checked_at = iso8601_now();
        match huggingface::check_update(&hf, &repo_id, &revision_ref).await {
            Ok(latest) => {
                let update_available = latest != installed_revision;
                out.push(HuggingFaceUpdateStatusPayload {
                    model_id: row.id,
                    repo_id,
                    revision_ref,
                    installed_revision,
                    latest_revision: Some(latest),
                    update_available,
                    checked_at,
                    error_code: None,
                });
            }
            Err(e) => out.push(HuggingFaceUpdateStatusPayload {
                model_id: row.id,
                repo_id,
                revision_ref,
                installed_revision,
                latest_revision: None,
                update_available: false,
                checked_at,
                error_code: Some(error_kind_str(&e)),
            }),
        }
    }
    Ok(out)
}
