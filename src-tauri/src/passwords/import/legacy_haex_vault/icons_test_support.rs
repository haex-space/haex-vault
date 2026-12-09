//! What only the tests need of `icons`: helpers that are no part of the app.

use super::*;

/// Every picture [`map_icon`] can return, for the test against the interface list.
pub(super) fn target_names() -> impl Iterator<Item = &'static str> {
    TARGETS.iter().copied()
}
