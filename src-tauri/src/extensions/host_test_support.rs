//! What only the tests need of `host`: helpers that are no part of the app.

use super::*;

impl ExtensionHost {
    /// Sets where model jobs get their adapters; only the first call counts.
    pub(crate) fn set_model_source(&self, source: Arc<dyn ModelSource>) {
        let _ = self.model_source.set(source);
    }
}
