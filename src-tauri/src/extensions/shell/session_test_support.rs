//! What only the tests need of `session`: helpers that are no part of the app.

use super::Session;

impl Session {
    /// The output events `frame` has open, if the reading waits for it.
    pub(in super::super) fn open_events(&self, frame: &str) -> Option<u64> {
        self.flow.open_of(frame)
    }
}
