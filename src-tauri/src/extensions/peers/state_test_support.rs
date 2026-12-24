//! What only the tests need of `state`: helpers that are no part of the app.

use super::*;
use crate::locks::lock_or_recover;

impl PeerState {
    /// Replaces the waits, so a test need not wait them out.
    pub(crate) fn set_timing(&self, timing: Timing) {
        *lock_or_recover(&self.timing) = timing;
    }

    /// How many events wait for a frame for `channel`, for the tests.
    pub(crate) fn held(&self, channel: Uuid) -> usize {
        self.pending().held(channel)
    }
}
