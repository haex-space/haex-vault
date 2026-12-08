//! What only the tests need of `diagnostic_log`: helpers that are no part of the app.

use super::*;

/// Serializes the tests that touch the statics above and the global max level.
pub(crate) static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Whether the timer of "Ausführlich" runs.
pub(crate) fn expiry_running() -> bool {
    EXPIRY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|(_, handle)| !handle.is_finished())
}
