//! Commands of the model checks (spec 113, contracts/model-checks.md). Guardrails: no agent calls them
//! (ADR 0006, as the commands of `diagnostic_log`).

use tauri::State;

use super::ModelCheckState;

/// Ends the running checks of the loading model: the checks that finished keep their results and the
/// load goes on to `ready`. Does nothing when no checks run.
#[tauri::command]
pub fn skip_model_checks(state: State<'_, ModelCheckState>) {
    state.skip();
}
