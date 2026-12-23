//! The commands and planning of versions that are not on the list (spec 122).

use tauri::{AppHandle, State};

use super::catalog::{Catalog, VendorDefinition};
use super::commands::{self, Plan};
use super::install::InstallError;
use super::platform::{self, PlatformKey};
use super::rating::{self, Rating};
use super::runtime::DelegateTools;
use super::status::CliToolStatus;
use super::vendor_release;
use crate::error::Result;
use crate::models::cancel::DownloadRegistry;
use crate::state::AppState;

/// [`commands::plan_install`], and a version that is not listed: the person confirmed it and the
/// vendor's signed manifest names its program.
pub(crate) async fn plan(
    tools: &DelegateTools,
    vendor: &VendorDefinition,
    version: Option<&str>,
    accept_untested: bool,
) -> std::result::Result<Plan, InstallError> {
    let listed = |wanted: &str| vendor.versions.iter().any(|e| e.version == wanted);
    if let Some(wanted) = version {
        match rating::rate(vendor, wanted, None) {
            Rating::Blocked => {
                return Err(InstallError::Blocked {
                    reason: blocked_reason(vendor, wanted),
                })
            }
            Rating::BelowMinimum => return Err(InstallError::BelowMinimum),
            _ => {}
        }
    }
    let Some(wanted) = version.filter(|wanted| vendor.updates.is_some() && !listed(wanted)) else {
        return commands::plan_for(tools, vendor, version);
    };
    if !accept_untested {
        return Err(InstallError::UntestedNotAccepted);
    }
    let host = PlatformKey::host().ok_or(InstallError::UnsupportedPlatform)?;
    let avx2 = platform::host_has_avx2();
    let (key, artifact) = vendor_release::verified_artifact(vendor, wanted, host, avx2).await?;
    commands::plan_selected(tools, vendor, host, wanted.to_string(), key, artifact)
}

fn blocked_reason(vendor: &VendorDefinition, version: &str) -> String {
    let updates = vendor.updates.as_ref();
    let parsed = semver::Version::parse(version).ok();
    updates
        .zip(parsed)
        .and_then(|(updates, version)| updates.blocked_reason(&version))
        .unwrap_or_default()
        .to_string()
}

/// Asks the vendor for its newest version (spec 122 FR-012): on the person's action (`force`) or
/// when the provider's view opens, which reuses an answer of the last hour. Installs nothing.
#[tauri::command]
pub async fn cli_tools_check_updates(
    app: AppHandle,
    state: State<'_, AppState>,
    running: State<'_, DownloadRegistry>,
    vendor: String,
    force: bool,
) -> Result<CliToolStatus> {
    commands::ensure_available()?;
    let tools = super::tools_of_open_vault(&app, &state)?;
    let definition = Catalog::active()
        .vendor(&vendor)
        .ok_or_else(|| commands::failed(InstallError::UnknownVendor))?;
    let vendor_dir = tools.paths().cli_tool_dir(tools.vault(), &vendor);
    state
        .gate()
        .run(vendor_release::check(definition, &vendor_dir, force))
        .await?
        .map_err(commands::failed)?;
    commands::emit_changed(&app, &vendor);
    Ok(commands::status_of(&tools, &running, &vendor, definition))
}

#[cfg(test)]
#[path = "commands_updates_tests.rs"]
mod tests;
