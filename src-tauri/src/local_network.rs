//! The permission to reach devices on the local network (spec 106, FR-020 to FR-024, research R13).
//!
//! Android 17 drops an app's local traffic without it, so a link or a sync between two devices on
//! one Wi-Fi runs through an iroh-Relay. Nothing depends on the answer: refused only means slower
//! (FR-022). The system is asked each time and no answer is stored, because the person can change it
//! in the system's settings at any moment.

use std::sync::OnceLock;

use serde::Serialize;
use tauri::{AppHandle, Runtime};
use tauri_plugin_haex_android::{HaexAndroidExt, Permission, PermissionState};
use ts_rs::TS;

use crate::error::{HaexError, Result};

/// Whether haex-vault may use the local network, as the system says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum LocalNetwork {
    Granted,
    /// Not allowed yet, and the system would still ask the person.
    Undecided,
    /// Refused for good: only the system's settings change it.
    Denied,
    /// This system has no such permission.
    NotRequired,
}

impl LocalNetwork {
    /// The state for the diagnostic log (FR-023). Not decided yet blocks the traffic just as a
    /// refusal does.
    pub fn word(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Undecided | Self::Denied => "denied",
            Self::NotRequired => "not required",
        }
    }
}

/// What the plugin can say about the permission; the tests stand in for the phone.
trait System {
    fn required(&self) -> std::result::Result<bool, String>;
    fn check(&self) -> std::result::Result<PermissionState, String>;
    fn request(&self) -> std::result::Result<PermissionState, String>;
}

impl<R: Runtime> System for AppHandle<R> {
    fn required(&self) -> std::result::Result<bool, String> {
        self.haex_android().local_network_required()
    }

    fn check(&self) -> std::result::Result<PermissionState, String> {
        self.haex_android()
            .check_permission(Permission::LocalNetwork)
    }

    fn request(&self) -> std::result::Result<PermissionState, String> {
        self.haex_android()
            .request_permission(Permission::LocalNetwork)
    }
}

fn read(state: PermissionState) -> LocalNetwork {
    match state {
        PermissionState::Granted => LocalNetwork::Granted,
        PermissionState::Denied => LocalNetwork::Denied,
        PermissionState::Prompt | PermissionState::PromptWithRationale => LocalNetwork::Undecided,
    }
}

/// The state without asking.
fn state(system: &impl System) -> std::result::Result<LocalNetwork, String> {
    if !system.required()? {
        return Ok(LocalNetwork::NotRequired);
    }
    system.check().map(read)
}

/// Asks the person where the system still would; blocks until they answer.
fn request(system: &impl System) -> std::result::Result<LocalNetwork, String> {
    match state(system)? {
        LocalNetwork::Undecided => system.request().map(read),
        decided => Ok(decided),
    }
}

/// Runs a call to the plugin, which blocks, off the async runtime.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> std::result::Result<T, String> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())
        .and_then(|answer| answer)
        .map_err(|reason| {
            log::warn!("local network permission: {reason}");
            HaexError::Io { reason }
        })
}

/// The state of the permission; never asks.
#[tauri::command]
pub async fn local_network_permission(app: AppHandle) -> Result<LocalNetwork> {
    blocking(move || state(&app)).await
}

/// Shows the system's question unless it is answered for good, and gives the outcome.
#[tauri::command]
pub async fn local_network_request(app: AppHandle) -> Result<LocalNetwork> {
    blocking(move || request(&app)).await
}

/// Opens the app's page in the system's settings, the only way back from a refusal for good.
#[tauri::command]
pub async fn local_network_open_settings(app: AppHandle) -> Result<()> {
    blocking(move || app.haex_android().open_app_settings()).await
}

type Probe = Box<dyn Fn() -> std::result::Result<LocalNetwork, String> + Send + Sync>;

/// How the diagnostic log reads the state: the code that watches a link has no app handle.
static PROBE: OnceLock<Probe> = OnceLock::new();

/// Lets the diagnostic log read the state from `app`; called once at the start.
pub fn install<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let _ = PROBE.set(Box::new(move || state(&app)));
}

/// The state as the diagnostic log names it, read now; "unknown" when it cannot be read.
pub async fn word_for_log() -> &'static str {
    tokio::task::spawn_blocking(|| PROBE.get().map(|probe| probe()))
        .await
        .ok()
        .flatten()
        .and_then(std::result::Result::ok)
        .map_or("unknown", LocalNetwork::word)
}

#[cfg(test)]
#[path = "local_network_tests.rs"]
mod tests;
