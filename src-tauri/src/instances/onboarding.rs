//! Whether this device still gets the onboarding (spec 127, FR-001, data-model.md).
//!
//! The mark is an empty file beside the vaults: the state belongs to the device and has to be read
//! before any vault is open. A device that has a vault counts as done and gets the mark, so deleting
//! its vaults later does not bring the onboarding back.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use tauri::AppHandle;

use crate::error::{HaexError, Result};

use super::list::scan;
use super::paths::vault_paths;
use super::paused::list_paused;

/// The mark's file name in the app's local data folder.
pub const DONE_MARK: &str = "onboarding-done";

/// Writes the mark. A mark that cannot be written is logged and changes no answer: the start page
/// shows all the same.
fn mark_done(mark: &Path) {
    if let Err(error) = fs::write(mark, []) {
        log::warn!("onboarding mark not written: {error}");
    }
}

/// Whether the onboarding is due: no mark, and neither a vault nor a paused link on the device.
fn due(mark: &Path, vaults_dir: &Path) -> Result<bool> {
    if mark.exists() {
        return Ok(false);
    }
    if scan(vaults_dir)?.is_empty() && list_paused(vaults_dir, SystemTime::now()).is_empty() {
        return Ok(true);
    }
    mark_done(mark);
    Ok(false)
}

#[tauri::command]
pub async fn onboarding_due(app: AppHandle) -> Result<bool> {
    let paths = vault_paths(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        due(&paths.root().join(DONE_MARK), &paths.vaults_dir())
    })
    .await
    .map_err(|e| HaexError::Io {
        reason: format!("onboarding check task failed: {e}"),
    })?
}

/// The person goes to the start page, or has finished: the onboarding does not come back.
#[tauri::command]
pub async fn onboarding_leave(app: AppHandle) -> Result<()> {
    mark_done(&vault_paths(&app)?.root().join(DONE_MARK));
    Ok(())
}

#[cfg(test)]
#[path = "onboarding_tests.rs"]
mod tests;
