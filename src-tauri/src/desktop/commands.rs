//! The window's commands for desktop control (spec 126). None of them starts a session: only the
//! agent's tool does, after the user's yes.

use tauri::State;

use super::control::{DesktopControls, DesktopSessionView};
use crate::error::HaexError;

#[tauri::command]
pub fn desktop_session_state(controls: State<'_, DesktopControls>) -> Option<DesktopSessionView> {
    controls.running.get().and_then(|running| running.view())
}

#[tauri::command]
pub fn desktop_session_stop(controls: State<'_, DesktopControls>) {
    if let Some(running) = controls.running.get() {
        running.stop();
    }
}

#[tauri::command]
pub fn desktop_session_continue(controls: State<'_, DesktopControls>) -> Result<(), HaexError> {
    match controls.running.get() {
        Some(running) => running
            .resume()
            .map_err(|reason| HaexError::InvalidInput { reason }),
        None => Ok(()),
    }
}

/// The user's answer to the start question; a question that is gone is not an error.
#[tauri::command]
pub fn desktop_session_answer(controls: State<'_, DesktopControls>, request_id: String, yes: bool) {
    controls.prompts.answer(&request_id, yes);
}

/// The window has covered what the running session hides, and says again whenever a tab of a
/// covered app opens or the last one closes.
#[tauri::command]
pub fn desktop_session_covered(controls: State<'_, DesktopControls>, passwords_open: bool) {
    if let Some(running) = controls.running.get() {
        running.covered(passwords_open);
    }
}
