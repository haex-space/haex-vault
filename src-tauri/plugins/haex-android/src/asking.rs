//! One permission question at a time, for the whole process.
//!
//! Tauri's Android `PluginManager` keeps a single callback for the answers to all plugins'
//! permission requests. A second request while the system's question is open replaces it, and the
//! first call then never returns. Every request from Rust, of this plugin and of others, goes
//! through [`ask_in_turn`].

use std::sync::Mutex;

use tauri::plugin::PermissionState;

static ASKING: Mutex<()> = Mutex::new(());

/// Gives the state `check` reports where it is not `open` to a question, without waiting for
/// anyone. Else waits for the question that is open, reads the state again and only then asks.
///
/// Blocks until the person answers: never call it on Android's main thread, which the system
/// needs to show the question and deliver the answer.
pub fn ask_in_turn<E>(
    check: impl Fn() -> Result<PermissionState, E>,
    open: impl Fn(PermissionState) -> bool,
    ask: impl FnOnce() -> Result<PermissionState, E>,
) -> Result<PermissionState, E> {
    let state = check()?;
    if !open(state) {
        return Ok(state);
    }
    // A poisoned lock still holds: its error carries the guard, and there is no data to mend.
    let _turn = ASKING.lock();
    let state = check()?;
    if !open(state) {
        return Ok(state);
    }
    ask()
}
