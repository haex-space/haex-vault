//! What only the tests need of `speed`: helpers that are no part of the app.

use super::*;

impl Meter {
    pub fn pending_sentences(&self) -> usize {
        self.answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}
