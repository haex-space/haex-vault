//! `extension_install_preview` and `extension_install` (US1).

use tauri::{AppHandle, State};
use uuid::Uuid;

use super::emit_changed;
use crate::error::{HaexError, Result};
use crate::extensions::backend;
use crate::extensions::bundle::{verify_bundle, Manifest};
use crate::extensions::commands::running_work::mode_of;
use crate::extensions::ids::extension_id;
use crate::extensions::registry::install::{install, InstallPreview};
use crate::extensions::registry::install_source::{
    preview_source, read_bundle, BundleSource, ExtensionInstallArgs,
};
use crate::extensions::registry::list::{list, ExtensionSummary};
use crate::marketplace::MarketplaceState;
use crate::passwords::clock::unix_millis;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::wm_session_commands::current_device_uuid;

fn join_error(error: tauri::Error) -> HaexError {
    HaexError::ExtensionInstall {
        reason: format!("install task: {error}"),
    }
}

/// Reads the bundle of `source` (a file chosen in the file dialog or a bundle downloaded from a
/// marketplace) and checks it; writes nothing. A marketplace bundle names its origin (FR-011).
#[tauri::command]
pub async fn extension_install_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    market: State<'_, MarketplaceState>,
    source: BundleSource,
) -> Result<InstallPreview> {
    let db = active_database(&state)?;
    let pending = std::sync::Arc::clone(&market.pending);
    tauri::async_runtime::spawn_blocking(move || preview_source(&db, &app, &pending, &source))
        .await
        .map_err(join_error)?
}

/// Checks the bundle again and installs it for the vault (FR-005). A marketplace bundle leaves
/// the pending slot after a successful install only; a refused one can be tried again.
#[tauri::command]
pub async fn extension_install(
    app: AppHandle,
    state: State<'_, AppState>,
    market: State<'_, MarketplaceState>,
    args: ExtensionInstallArgs,
) -> Result<ExtensionSummary> {
    let db = active_database(&state)?;
    let device = current_device_uuid(&app, &db)?;
    let opener = app.clone();
    let pending = std::sync::Arc::clone(&market.pending);
    let host = state.extensions();
    let id = tauri::async_runtime::spawn_blocking(move || {
        let now = unix_millis(std::time::SystemTime::now());
        // Resolve and verify before the gate: failures must not change the registry or permissions.
        let source = args.source.clone();
        let bundle = read_bundle(&opener, &pending, &source)?;
        let verified = verify_bundle(&bundle.bytes)?;
        let manifest = Manifest::from_verified(&verified)?;
        // Reject unsupported components before draining a running backend. `install` repeats this
        // admission check against the same bytes before it writes the registry.
        backend::install_check::check_bundle(&verified, &manifest)?;
        let extension_id = extension_id(&manifest.public_key, &manifest.name);
        crate::extensions::registry::install::reject_unconfirmed_downgrade(
            &db,
            extension_id,
            manifest.version.clone(),
            args.confirmed,
        )?;
        crate::extensions::registry::install::reject_unconfirmed_resources(
            &db,
            extension_id,
            &manifest,
            args.confirmed,
        )?;
        // Hold calls across the registry write so no backend observes the old bundle mid-update.
        let change_id = args
            .change_id
            .as_deref()
            .map(Uuid::parse_str)
            .transpose()
            .map_err(|_| HaexError::ExtensionNotFound)?;
        let installed =
            host.backend_change_with_id(extension_id, mode_of(args.running), change_id, || {
                let installed = install(
                    &db,
                    &bundle.bytes,
                    args.accepted,
                    args.confirmed,
                    device,
                    now,
                )?;
                if let BundleSource::Marketplace { id } = &source {
                    pending.take(id);
                }
                Ok::<_, HaexError>(installed)
            })?;
        let id = installed.ids.extension_id.to_string();
        let summary = db
            .read_blocking(move |q| list(q, device).map_err(Into::into))?
            .into_iter()
            .find(|s| s.id == id)
            .ok_or(HaexError::ExtensionNotFound)?;
        Ok::<_, HaexError>(summary)
    })
    .await
    .map_err(join_error)??;
    emit_changed(&app, vec![id.id.clone()]);
    Ok(id)
}
