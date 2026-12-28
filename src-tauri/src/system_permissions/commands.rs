//! The commands of the system's permissions (spec 127, contracts/tauri-commands.md). None needs an
//! open vault, and none is an action of an agent: the answer is the person's own.

use tauri::AppHandle;
use tauri_plugin_haex_android::HaexAndroidExt;

use super::{Answer, SystemPermission, SystemPermissionEntry, SystemPermissionState};
use crate::error::{HaexError, Result};

/// Runs a call to the plugin, which blocks, off the async runtime.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Answer<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())
        .and_then(|answer| answer)
        .map_err(|reason| {
            log::warn!("system permission: {reason}");
            HaexError::Io { reason }
        })
}

/// The permissions this system has, with their states; empty on a desktop. Never asks.
#[tauri::command]
pub async fn system_permissions_list(app: AppHandle) -> Result<Vec<SystemPermissionEntry>> {
    blocking(move || Ok(super::list(&app))).await
}

/// Shows the system's question unless it is answered for good, and gives the outcome; `None` where
/// the system has no such permission. A second question waits for the first. For all files the
/// system may open a page instead, which is not waited for, and the state is the one at that moment.
#[tauri::command]
pub async fn system_permission_request(
    app: AppHandle,
    permission: SystemPermission,
) -> Result<Option<SystemPermissionState>> {
    blocking(move || super::request(&app, permission)).await
}

/// Opens the app's page in the system's settings, the only way back from a refusal for good.
#[tauri::command]
pub async fn system_permissions_open_settings(app: AppHandle) -> Result<()> {
    blocking(move || app.haex_android().open_app_settings()).await
}
