//! What only the tests need of `throttle`: helpers that are no part of the app.

use super::*;

impl Throttle {
    /// Endpoint ids remembered now.
    pub(crate) fn endpoints(&self) -> usize {
        self.counters().endpoints.len()
    }
}
