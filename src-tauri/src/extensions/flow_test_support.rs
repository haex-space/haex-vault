//! What only the tests need of `flow`: helpers that are no part of the app.

use super::*;

impl Flow {
    /// The events `frame` has open, if it is waited for.
    pub(in super::super) fn open_of(&self, frame: &str) -> Option<u64> {
        self.lock()
            .frames
            .get(frame)
            .filter(|c| c.acking)
            .map(Counter::open)
    }
}

impl Flow {
    /// The bytes `frame` has open, if it is waited for.
    pub(in super::super) fn open_bytes_of(&self, frame: &str) -> Option<u64> {
        self.lock()
            .frames
            .get(frame)
            .filter(|c| c.acking)
            .map(|c| c.open_bytes)
    }
}
