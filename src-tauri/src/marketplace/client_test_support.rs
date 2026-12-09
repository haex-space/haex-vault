//! What only the tests need of `client`: helpers that are no part of the app.

use super::*;

impl AuthHeader {
    /// The header value, for the tests of other modules that check what an entry makes of itself.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}
