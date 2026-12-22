//! What a backend may call (spec 110, FR-009, FR-025, `contracts/bridge-backend.md` §2).
//!
//! A backend may call every method its frame may, with the same checks, the same prompts and the
//! same effect: no more (it is the extension's own code, never a new principal) and no less. The
//! one exception is [`NOT_FOR_BACKENDS`]. A new bridge method needs no entry here; it is available
//! to backends from the day it is in the allowlist.
//!
//! **Checklist for the author of a new bridge method** (put it in the method's doc comment):
//!
//! 1. What happens if the method is called twice in a row from a clean state? A backend call that
//!    needs a permission ends with 1004, the prompt is raised after the invocation, and the SDK
//!    repeats the call (research R7), so work before the first request that may prompt happens
//!    again.
//! 2. Can it block, and on what? Then it is not inline (`backend/host_runner.rs`), and its wait
//!    has a bound of its own.
//! 3. Does it wait for the user? Then it waits through `blocking::user_wait`, so the invocation's
//!    clock stands still for the wait.
//! 4. Does it start something that outlives the call? Then the extension owns it, and the
//!    existing end conditions (the frame's close, a change of the extension, the vault's close)
//!    apply.

use super::allowlist::all_methods;

/// The methods a backend may not call. Adding a name is a change to the contract table, to this
/// list and to its test, reviewed like any bridge change.
pub static NOT_FOR_BACKENDS: &[&str] = &[
    // A backend must not start an invocation, its own included (FR-024, recursion).
    "extension_backend_call",
    // A connection belongs to the frame that opened it and ends with it; a backend has no frame
    // of its own to own one (spec 123 FR-020).
    "extension_web_socket_open",
    "extension_web_socket_send",
    "extension_web_socket_ack",
    "extension_web_socket_close",
];

/// Whether `method` is a bridge method a backend may call. Pure: no handler runs.
pub fn backend_allows(method: &str) -> bool {
    !NOT_FOR_BACKENDS.contains(&method) && all_methods().any(|known| known.name == method)
}
