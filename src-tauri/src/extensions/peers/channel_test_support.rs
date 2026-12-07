//! What only the tests need of `channel`: helpers that are no part of the app.

use super::*;

impl Channel {
    /// The largest datagram the connection can carry now, for the tests of research R2.
    pub(crate) fn max_datagram_size(&self) -> Option<usize> {
        self.connection.max_datagram_size()
    }
}
