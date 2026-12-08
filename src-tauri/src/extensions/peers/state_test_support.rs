//! What only the tests need of `state`: helpers that are no part of the app.

use super::*;

impl PeerState {
    /// Replaces the waits, so a test need not wait them out.
    pub(crate) fn set_timing(&self, timing: Timing) {
        *self.timing.lock().unwrap_or_else(PoisonError::into_inner) = timing;
    }

    /// How many events wait for a frame for `channel`, for the tests.
    pub(crate) fn held(&self, channel: Uuid) -> usize {
        self.pending().held(channel)
    }
}
