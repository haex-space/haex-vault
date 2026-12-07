//! What only the tests need of `admission`: helpers that are no part of the app.

use super::*;

impl PeerProtocol {
    /// The handler with a shorter wait for the admission message, so a test need not wait out
    /// [`ADMISSION_LIMIT`].
    pub(crate) fn with_admission_limit(mut self, limit: Duration) -> Self {
        self.admission_limit = limit;
        self
    }
}
