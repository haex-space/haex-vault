//! The Tauri commands of the tool manager (spec 094, `contracts/tauri-commands.md`).
//!
//! All of them work on the vault that is open: the vault gate supplies it, and no command takes a
//! path, a URL or a checksum from the frontend (they come from the catalog). They are unavailable
//! where the device has no CLI delegates (Android, iOS) with the same reason the delegates give.

use std::sync::Arc;

use semver::Version;
use tauri::{AppHandle, Emitter, State};

use super::catalog::{Artifact, Catalog, VendorDefinition};
use super::commands_updates;
use super::install::{self, InstallContext, InstallError, Phase, Progress};
use super::installed::{self, Resolution};
use super::platform::{self, PlatformKey};
use super::rating::{self, Rating};
use super::runtime::DelegateTools;
use super::selection;
use super::status::{self, CliToolChanged, CliToolPhase, CliToolProgress, CliToolStatus};
use super::uses;
use crate::error::{HaexError, Result};
use crate::models::cancel::DownloadRegistry;
use crate::state::AppState;

pub const EVENT_PROGRESS: &str = "cli-tool-progress";
pub const EVENT_CHANGED: &str = "cli-tool-changed";

/// The key an install of `vendor` registers under in the registry of running transfers.
fn registry_key(vendor: &str) -> String {
    format!("cli-tool:{vendor}")
}

pub(super) fn ensure_available() -> Result<()> {
    if crate::platform::capabilities().cli_delegates {
        Ok(())
    } else {
        Err(HaexError::InvalidInput {
            reason: "backend unavailable: platform: CLI delegates are not available on this device"
                .into(),
        })
    }
}

pub(super) fn failed(error: InstallError) -> HaexError {
    HaexError::InvalidInput {
        reason: error.to_string(),
    }
}

/// The status of every vendor of the catalog, in catalog order.
pub(crate) fn status_of_all(
    tools: &DelegateTools,
    running: &DownloadRegistry,
) -> Vec<CliToolStatus> {
    Catalog::active()
        .vendors
        .iter()
        .map(|vendor| status_of(tools, running, &vendor.vendor, vendor))
        .collect()
}

pub(super) fn status_of(
    tools: &DelegateTools,
    running: &DownloadRegistry,
    vendor_id: &str,
    vendor: &super::catalog::VendorDefinition,
) -> CliToolStatus {
    status::derive(
        vendor,
        &tools.paths().cli_tool_dir(tools.vault(), vendor_id),
        PlatformKey::host(),
        platform::host_has_avx2(),
        running.is_running(&registry_key(vendor_id)),
        tools.containment().level(),
    )
}

/// What an install request comes to once it is checked against the catalog.
pub(crate) enum Plan {
    /// The requested version is the one in use; nothing to do.
    AlreadyInstalled,
    Install(Box<InstallContext>),
}

/// Checks a listed `version` of `vendor` against this device and builds the context of the
/// install. The newest listed version that has a program for this device is the default; a
/// version that is given must be on the list.
pub(crate) fn plan_for(
    tools: &DelegateTools,
    vendor: &VendorDefinition,
    version: Option<&str>,
) -> std::result::Result<Plan, InstallError> {
    plan_for_host(
        tools,
        vendor,
        version,
        PlatformKey::host(),
        platform::host_has_avx2(),
    )
}

/// [`plan_for`] for a device given by its key and its CPU's AVX2 answer (a test names its own).
pub(crate) fn plan_for_host(
    tools: &DelegateTools,
    vendor: &VendorDefinition,
    version: Option<&str>,
    host: Option<PlatformKey>,
    avx2: bool,
) -> std::result::Result<Plan, InstallError> {
    if vendor.versions.is_empty() {
        return Err(InstallError::NoTestedVersion);
    }
    let host = host.ok_or(InstallError::UnsupportedPlatform)?;
    let (entry, platform, artifact) = match version {
        Some(wanted) => {
            let entry = vendor
                .versions
                .iter()
                .find(|entry| entry.version == wanted)
                .ok_or(InstallError::UnknownVersion)?;
            let (platform, artifact) = entry
                .artifact_for(host, avx2)
                .ok_or(InstallError::UnsupportedPlatform)?;
            (entry, platform, artifact)
        }
        None => {
            let found = vendor
                .newest_for(host, avx2)
                .ok_or(InstallError::UnsupportedPlatform)?;
            (found.version, found.platform, found.artifact)
        }
    };
    let version = entry.version.clone();
    plan_selected(tools, vendor, host, version, platform, artifact.clone())
}

/// The plan for a program that is decided: a listed one, or one the vendor's signed manifest
/// names (spec 122).
pub(crate) fn plan_selected(
    tools: &DelegateTools,
    vendor: &VendorDefinition,
    host: PlatformKey,
    version: String,
    platform: PlatformKey,
    artifact: Artifact,
) -> std::result::Result<Plan, InstallError> {
    let vendor_id = vendor.vendor.as_str();
    let vendor_dir = tools.paths().cli_tool_dir(tools.vault(), vendor_id);
    let mut found = installed::scan(&vendor_dir, vendor, Some(host));
    if let Resolution::Usable(current) = installed::resolve_found(&found) {
        // An install never switches to an older version: that is the revert's job (FR-022).
        let wanted = Version::parse(&version).ok();
        let have = Version::parse(&current.version).ok();
        // Except from a version that is not tested to a tested one, older or newer: that is one
        // step, which an unconfirmed or still used version does not hold up (spec 122 FR-010).
        let to_tested = rating::rate(vendor, &version, None) == Rating::Tested
            && rating::rate(vendor, &current.version, None) != Rating::Tested;
        if to_tested {
            let chosen = selection::choose_installed(&vendor_dir, &version, vendor, Some(host))
                .map_err(|e| InstallError::Io {
                    reason: format!("keep the chosen version: {e}"),
                })?;
            if chosen {
                return Ok(Plan::AlreadyInstalled);
            }
        } else if wanted.is_some() && have.is_some() && wanted <= have {
            return Ok(Plan::AlreadyInstalled);
        }
        // An update keeps the version in use as the way back until the new one is confirmed, so
        // a second one must wait: the way back would be gone, or unclear (FR-022).
        if !to_tested && !current.confirmed && installed::previous_version(&found).is_some() {
            return Err(InstallError::UnconfirmedUpdate);
        }
        if !to_tested && current.confirmed && installed::older_remains(&found) {
            // A deletion that an earlier run's end or a failure left pending may be doable now.
            uses::prune(&vendor_dir, vendor, Some(host));
            found = installed::scan(&vendor_dir, vendor, Some(host));
            if installed::older_remains(&found) {
                return Err(InstallError::VersionInUse);
            }
        }
    }
    Ok(Plan::Install(Box::new(InstallContext {
        vendor: Arc::new(vendor.clone()),
        version,
        artifact,
        platform,
        vendor_dir,
        home: tools.paths().home(tools.vault()),
        run_root: tools.paths().run_root(tools.vault()),
        containment: tools.containment().clone(),
        record: tools.record(),
    })))
}

fn phase_of(phase: Phase) -> CliToolPhase {
    match phase {
        Phase::Downloading => CliToolPhase::Downloading,
        Phase::Verifying => CliToolPhase::Verifying,
        Phase::Unpacking => CliToolPhase::Unpacking,
        Phase::Publishing => CliToolPhase::Publishing,
    }
}

pub(super) fn emit_changed(app: &AppHandle, vendor: &str) {
    let _ = app.emit(
        EVENT_CHANGED,
        CliToolChanged {
            vendor: vendor.to_string(),
        },
    );
}

/// The tools of the open vault, one entry per vendor of the catalog. Reads the file tree only.
#[tauri::command]
pub async fn cli_tools_status(
    app: AppHandle,
    state: State<'_, AppState>,
    running: State<'_, DownloadRegistry>,
) -> Result<Vec<CliToolStatus>> {
    ensure_available()?;
    let tools = super::tools_of_open_vault(&app, &state)?;
    Ok(status_of_all(&tools, &running))
}

/// Installs the newest listed version of `vendor` for this device into the open vault, or the
/// listed `version` given (tests and the quickstart; the UI never sends one). Used for the first
/// install and, with US3, for an update.
#[tauri::command]
pub async fn cli_tools_install(
    app: AppHandle,
    state: State<'_, AppState>,
    running: State<'_, DownloadRegistry>,
    vendor: String,
    version: Option<String>,
    accept_untested: Option<bool>,
) -> Result<CliToolStatus> {
    ensure_available()?;
    let tools = super::tools_of_open_vault(&app, &state)?;
    let definition = Catalog::active()
        .vendor(&vendor)
        .ok_or_else(|| failed(InstallError::UnknownVendor))?;

    let accept = accept_untested.unwrap_or(false);
    // Claimed before the plan: for a version that is not listed the plan asks the vendor, which
    // shows as an install and can be cancelled like one.
    let slot = running
        .try_begin(&registry_key(&vendor))
        .ok_or_else(|| failed(InstallError::Locked))?;
    emit_changed(&app, &vendor);
    let planned = state
        .gate()
        .run(async {
            tokio::select! {
                () = slot.token().cancelled() => Err(InstallError::Cancelled),
                planned = commands_updates::plan(&tools, definition, version.as_deref(), accept) => {
                    planned
                }
            }
        })
        .await;
    let context = match planned {
        Ok(Ok(Plan::Install(context))) => context,
        ended => {
            drop(slot);
            // Also after a switch to an installed version, which the other views must learn.
            emit_changed(&app, &vendor);
            ended?.map_err(failed)?;
            return Ok(status_of(&tools, &running, &vendor, definition));
        }
    };

    let progress_app = app.clone();
    let progress_vendor = vendor.clone();
    let outcome = state
        .gate()
        .run(install::install(
            &context,
            slot.token(),
            move |p: Progress| {
                let _ = progress_app.emit(
                    EVENT_PROGRESS,
                    CliToolProgress {
                        vendor: progress_vendor.clone(),
                        phase: phase_of(p.phase),
                        bytes_done: p.bytes_done,
                        bytes_total: p.bytes_total,
                    },
                );
            },
        ))
        .await;
    drop(slot);
    emit_changed(&app, &vendor);

    outcome?.map_err(failed)?;
    Ok(status_of(&tools, &running, &vendor, definition))
}

/// Goes back to the older version while the newest is unconfirmed (spec FR-022): deletes the
/// newest and leaves the older one in use. Refused while a run of the tool is in progress, and
/// while an install of it runs. haex-vault never calls this by itself.
pub(crate) fn revert_tool(
    tools: &DelegateTools,
    vendor: &VendorDefinition,
) -> std::result::Result<(), InstallError> {
    let vendor_dir = tools.paths().cli_tool_dir(tools.vault(), &vendor.vendor);
    if uses::vendor_in_use(&vendor_dir) {
        return Err(InstallError::InUse);
    }
    installed::revert(&vendor_dir, vendor, PlatformKey::host())
        .map(|_| ())
        .map_err(|error| match error {
            installed::RevertError::NothingToRevert => InstallError::NothingToRevert,
            installed::RevertError::Io => InstallError::Io {
                reason: "remove the new version".into(),
            },
        })
}

/// Goes back to the version before an update that has not been confirmed.
#[tauri::command]
pub async fn cli_tools_revert(
    app: AppHandle,
    state: State<'_, AppState>,
    running: State<'_, DownloadRegistry>,
    vendor: String,
) -> Result<CliToolStatus> {
    ensure_available()?;
    let tools = super::tools_of_open_vault(&app, &state)?;
    let definition = Catalog::active()
        .vendor(&vendor)
        .ok_or_else(|| failed(InstallError::UnknownVendor))?;
    let slot = running
        .try_begin(&registry_key(&vendor))
        .ok_or_else(|| failed(InstallError::Locked))?;
    let reverted = {
        let tools = tools.clone();
        // Deleting a version touches many files.
        tokio::task::spawn_blocking(move || revert_tool(&tools, definition))
            .await
            .map_err(|error| HaexError::InvalidInput {
                reason: format!("cli_tools.io_error: {error}"),
            })?
    };
    drop(slot);
    reverted.map_err(failed)?;
    emit_changed(&app, &vendor);
    Ok(status_of(&tools, &running, &vendor, definition))
}

/// Removes every installed version of `vendor` in the vault (spec 094 US4, FR-014): the vendor's
/// folder goes, the vault's home and the other vendors stay. Refused while a run of the tool is in
/// progress. A vendor that has nothing installed is already removed.
pub(crate) fn remove_tool(
    tools: &DelegateTools,
    vendor: &VendorDefinition,
) -> std::result::Result<(), InstallError> {
    let vendor_dir = tools.paths().cli_tool_dir(tools.vault(), &vendor.vendor);
    if uses::vendor_in_use(&vendor_dir) {
        return Err(InstallError::InUse);
    }
    match std::fs::remove_dir_all(&vendor_dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(InstallError::Io {
            reason: "remove the tool".into(),
        }),
    }
}

/// Removes the tool of `vendor` from the open vault. The stored connection is the caller's to
/// remove (the settings page does it with the tool).
#[tauri::command]
pub async fn cli_tools_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    running: State<'_, DownloadRegistry>,
    vendor: String,
) -> Result<CliToolStatus> {
    ensure_available()?;
    let tools = super::tools_of_open_vault(&app, &state)?;
    let definition = Catalog::active()
        .vendor(&vendor)
        .ok_or_else(|| failed(InstallError::UnknownVendor))?;
    // An install and a removal of one vendor never overlap.
    let slot = running
        .try_begin(&registry_key(&vendor))
        .ok_or_else(|| failed(InstallError::Locked))?;
    let removed = {
        let tools = tools.clone();
        // Deleting a tool touches many files.
        tokio::task::spawn_blocking(move || remove_tool(&tools, definition))
            .await
            .map_err(|error| HaexError::InvalidInput {
                reason: format!("cli_tools.io_error: {error}"),
            })?
    };
    drop(slot);
    emit_changed(&app, &vendor);
    removed.map_err(failed)?;
    Ok(status_of(&tools, &running, &vendor, definition))
}

/// Cancels a running install of `vendor` in the open vault. Idempotent.
#[tauri::command]
pub fn cli_tools_cancel(running: State<'_, DownloadRegistry>, vendor: String) {
    running.cancel(&registry_key(&vendor));
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
