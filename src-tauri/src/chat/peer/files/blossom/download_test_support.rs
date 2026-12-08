//! What only the tests need of `download`: helpers that are no part of the app.

use super::*;

impl Download {
    /// The same download with another patience, for the tests.
    pub fn with_patience(mut self, patience: Patience) -> Self {
        self.patience = patience;
        self
    }
}
