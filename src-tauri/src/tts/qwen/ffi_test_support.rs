//! What only the tests need of `ffi`: helpers that are no part of the app.

use super::*;

/// Frees the handle named `name` with `free`, unless a test records the order instead
/// (`ffi_tests`); then `free` is not called, so a test can drop owners of dangling pointers.
pub(super) fn release(name: &'static str, free: impl FnOnce()) {
    if !freed::note(name) {
        free();
    }
}
