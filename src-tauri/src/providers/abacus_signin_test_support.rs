//! What only the tests need of `abacus_signin`: helpers that are no part of the app.

use super::*;

impl Client {
    /// A shorter wait than the ten minutes, so a test need not wait that long.
    pub(crate) fn with_wait_limit(mut self, limit: Duration) -> Self {
        self.wait_limit = limit;
        self
    }
}
