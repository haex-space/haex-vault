//! The state of the local network permission in the diagnostic log (spec 106, FR-023): without it
//! Android 17 drops local traffic, and a link on one Wi-Fi runs through an iroh-Relay.

use std::sync::OnceLock;

use tauri::{AppHandle, Runtime};

use super::{state, Answer, SystemPermission, SystemPermissionState};

type Probe = Box<dyn Fn() -> Answer<Option<SystemPermissionState>> + Send + Sync>;

/// How the diagnostic log reads the state: the code that watches a link has no app handle.
static PROBE: OnceLock<Probe> = OnceLock::new();

/// Lets the diagnostic log read the state from `app`; called once at the start.
pub fn install<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let _ = PROBE.set(Box::new(move || {
        state(&app, SystemPermission::LocalNetwork)
    }));
}

/// Not decided yet blocks the traffic just as a refusal does.
pub(super) fn word(state: Option<SystemPermissionState>) -> &'static str {
    match state {
        None => "not required",
        Some(SystemPermissionState::Granted) => "granted",
        Some(SystemPermissionState::Unknown) => "unknown",
        Some(
            SystemPermissionState::Undecided
            | SystemPermissionState::Refused
            | SystemPermissionState::Denied,
        ) => "denied",
    }
}

/// The state as the diagnostic log names it, read now; "unknown" when it cannot be read.
pub async fn local_network_word() -> &'static str {
    tokio::task::spawn_blocking(|| PROBE.get().map(|probe| probe()))
        .await
        .ok()
        .flatten()
        .and_then(std::result::Result::ok)
        .map_or("unknown", word)
}
