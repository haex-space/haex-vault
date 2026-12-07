//! What only the tests need of `gate`: helpers that are no part of the app.

use super::*;

impl Gate {
    pub(crate) fn waiting(&self, extension: Uuid) -> usize {
        self.of(extension).state().waiting
    }
}
