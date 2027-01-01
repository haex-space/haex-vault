//! The capability table for the interface, and leaving the app.

use tauri::AppHandle;
use tauri_plugin_haex_android::HaexAndroidExt;

use super::{capabilities, PlatformCapabilities};
use crate::error::{HaexError, Result};

/// What this device can do; the interface reads it once at start.
#[tauri::command]
pub fn platform_capabilities() -> PlatformCapabilities {
    let mut table = capabilities();
    table.desktop_control &= crate::desktop::available();
    table
}

/// Puts the app in the background, as the back gesture on the first page of the onboarding does
/// (spec 127, research R12). Does nothing where there is no such gesture.
#[tauri::command]
pub async fn platform_leave_app(app: AppHandle) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || app.haex_android().leave_app())
        .await
        .map_err(|error| error.to_string())
        .and_then(|answer| answer)
        .map_err(|reason| HaexError::Io { reason })
}
