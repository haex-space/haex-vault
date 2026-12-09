//! What only the tests need of `slot`: helpers that are no part of the app.

use super::*;

impl Shared {
    /// Records and announces how far the snapshot has come, if `id` is still live. Announces when
    /// the whole percent changes or the total does, and also after every [`ANNOUNCE_BYTES`] inside one
    /// percent, so a large vault does not flood the interface with events and the speed on the
    /// screen (which averages over a few seconds) still gets a sample every megabyte.
    pub(in super::super) fn transferred(&self, id: u64, progress: LinkProgress) {
        self.transferred_with_id(id, [0; 32], progress);
    }
}
