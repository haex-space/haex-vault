//! Importing a GGUF from the file dialog and listing and deleting the models installed on this device.

use super::super::{backup, import, paths};
use super::{
    register_downloaded, staging_path, ImportModelArgs, InstalledModelPayload,
    RegisterDownloadedArgs,
};
use crate::chat::local_model::{chosen_local_model, deactivate};
use crate::chat::session::ChatState;
use crate::error::{HaexError, Result};
use crate::models::cancel::DownloadRegistry;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::models::{self as models_store, SourceKind};
use std::path::Path;
use tauri::{AppHandle, State};

/// Imports a GGUF the operator chose in the file dialog.
#[tauri::command]
pub async fn import_model_from_file(
    app: AppHandle,
    state: State<'_, AppState>,
    downloads: State<'_, DownloadRegistry>,
    args: ImportModelArgs,
) -> Result<InstalledModelPayload> {
    // Like a download, an import holds no chat operation lock (#837); it is counted, so clearing the
    // models (spec 112) can tell that one runs.
    let _running = downloads
        .begin_import()
        .ok_or_else(|| HaexError::LocalDataBusy {
            kind_id: "models".into(),
            reason: "models are being cleared".into(),
        })?;
    let db = active_database(&state)?;
    let filename = args
        .filename
        .or_else(|| Some(crate::files::picked::display_name(&app, &args.source_path)))
        .filter(|name| !name.is_empty())
        .ok_or_else(|| HaexError::InvalidInput {
            reason: "source path has no filename".into(),
        })?;
    let _publication_lock =
        paths::acquire_model_publication_lock(&app, &args.id, &state.gate().token()).await?;
    if let Some(existing) = paths::canonical_model_file(&app, &args.id)? {
        if existing.filename != filename {
            return Err(HaexError::InvalidInput {
                reason: format!(
                    "model slug '{}' already has finalized GGUF '{}'; cannot add '{}'",
                    args.id, existing.filename, filename
                ),
            });
        }
    }
    let destination = paths::model_file_path(&app, &args.id, &filename)?;
    let staging = staging_path(&destination);
    let relative = paths::relative_path(&args.id, &filename)?;
    let copy = import::copy_into_managed(app.clone(), args.source_path, staging.clone());
    let bytes = state.gate().run(copy).await??;
    register_downloaded(RegisterDownloadedArgs {
        db,
        id: args.id,
        name: args.name,
        relative,
        staged_path: staging,
        destination,
        size_bytes: bytes as i64,
        context_window: args.context_window,
        tokenizer_repo: Some(args.tokenizer_repo),
        source_kind: SourceKind::Imported,
        hf_repo: None,
        hf_filename: None,
        hf_revision: None,
        hf_revision_ref: None,
        pinned: None,
    })
    .await
}

/// Lists all locally installed models on this device.
///
/// The filesystem under `<AppLocalData>/models/<slug>/<file.gguf>` is
/// authoritative for "installed here" (spec 002 §"Installed model" and
/// ADR-0001). Discovery scans that root, resolves each slug's canonical
/// file via [`paths::canonical_model_file`], and joins it with the
/// synchronised `models` catalog row. Slugs without a matching row —
/// and slugs whose canonical-file resolution errors (e.g. multiple
/// finalised GGUFs in one slug directory) — are skipped rather than
/// failing the whole call, mirroring the tolerance in
/// `resolve_default_model` so one broken slug cannot make the entire
/// installed-model list unavailable.
///
/// Lists installed models and joins their on-disk files with the vault
/// catalog. Metadata backfills run during vault-open maintenance, so this
/// read command does not commit or wake the sync service.
#[tauri::command]
pub async fn list_installed_models(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<InstalledModelPayload>> {
    let db = active_database(&state)?;

    // Resolve the models root and canonical files on the async runtime's
    // blocking pool so all filesystem syscalls stay off the executor.
    // Per-slug tolerance: a slug
    // whose resolver errors (e.g. `canonical_model_file` ambiguity from
    // two finalised GGUFs under one slug — see `paths::canonical_model_file`)
    // is skipped so a single broken slug does not make the whole
    // installed-model list unusable. Same shape as `resolve_default_model`
    // which already skips such slugs via `if let Ok(Some(_))`.
    let app_for_scan = app.clone();
    let canonical_files = tauri::async_runtime::spawn_blocking(move || {
        let models_root = paths::models_root(&app_for_scan)?;
        let slug_dirs = scan_installed_slug_dirs(&models_root)?;
        let mut resolved: Vec<(String, paths::CanonicalModelFile)> = Vec::new();
        for slug in slug_dirs {
            if let Ok(Some(cf)) = paths::canonical_model_file(&app_for_scan, &slug) {
                resolved.push((slug, cf));
            }
        }
        Ok::<_, HaexError>(resolved)
    })
    .await
    .map_err(|e| HaexError::CrdtInit {
        reason: format!("list_installed_models scan join: {e}"),
    })??;

    let payload = db
        .read(move |r| {
            let mut out = Vec::with_capacity(canonical_files.len());
            for (slug, cf) in canonical_files {
                let Some(row) = models_store::get_model(r, &slug)? else {
                    continue;
                };
                out.push(InstalledModelPayload::from_row(
                    row,
                    cf.relative_path,
                    cf.size_bytes as i64,
                ));
            }
            Ok(out)
        })
        .await?;
    Ok(payload)
}

/// The subdirectories of `models_root` that name an installed model slug, sorted for a stable
/// listing. A missing root is "nothing installed", not an error. Skips `.locks/` (spec 013 T071):
/// a dot-directory is never a model slug — `validate_slug` already rejects a leading dot for
/// anything created through us.
pub(super) fn scan_installed_slug_dirs(models_root: &Path) -> Result<Vec<String>> {
    let mut slug_dirs: Vec<String> = Vec::new();
    match std::fs::read_dir(models_root) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(HaexError::from)?;
                if !entry.file_type().map_err(HaexError::from)?.is_dir() {
                    continue;
                }
                if let Some(name) = entry.file_name().to_str() {
                    if !name.starts_with('.') {
                        slug_dirs.push(name.to_string());
                    }
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(HaexError::from(e)),
    }
    // Deterministic ordering — the frontend can rely on stable listings
    // between calls without sorting itself.
    slug_dirs.sort();
    Ok(slug_dirs)
}

/// Removes the on-disk GGUF file for a model slug. The `models` row
/// stays in place because it is synced catalog/source metadata; deleting
/// the file only removes it from this device's installed list (spec 002
/// §"Installed model", data-model.md "Löschen der lokalen Datei entfernt
/// nicht die synchronisierte Metadatenzeile"). Idempotent when the file
/// is already absent.
#[tauri::command]
pub async fn delete_installed_model(
    app: AppHandle,
    state: State<'_, AppState>,
    chat: State<'_, ChatState>,
    id: String,
) -> Result<()> {
    // The active local model is let go first: its file must not go while it is in memory, and
    // the choice must not point at a file that is gone.
    if chosen_local_model(&state).await?.as_deref() == Some(id.as_str())
        || chat.session_for_local_model(&id).is_some()
    {
        deactivate(&state, &chat).await?;
    }
    let Some(canonical) = paths::canonical_model_file(&app, &id)? else {
        return Ok(());
    };
    tokio::fs::remove_file(&canonical.absolute_path)
        .await
        .map_err(|e| HaexError::Io {
            reason: format!("remove {}: {e}", canonical.absolute_path.display()),
        })?;
    // A backup left behind would come back as the model at the next start.
    backup::remove_backups(&canonical.absolute_path)?;
    Ok(())
}
