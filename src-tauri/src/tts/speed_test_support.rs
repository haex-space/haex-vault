//! What only the tests need of `speed`: helpers that are no part of the app.

use super::*;
use crate::locks::lock_or_recover;

impl Meter {
    pub fn pending_sentences(&self) -> usize {
        lock_or_recover(&self.answer).len()
    }
}
