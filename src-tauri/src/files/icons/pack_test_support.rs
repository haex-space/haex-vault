//! What only the tests need of `pack`: helpers that are no part of the app.

use super::*;

impl Pack {
    /// The files of the pack by name, for the tests of the bundled packs.
    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }
}
