//! What only the tests need of `pending`: helpers that are no part of the app.

use super::*;

impl PendingOpens {
    /// How many events wait for `channel`.
    pub(in super::super) fn held(&self, channel: Uuid) -> usize {
        self.0.get(&channel).map_or(0, |waiting| waiting.held.len())
    }
}
