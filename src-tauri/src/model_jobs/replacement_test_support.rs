//! What only the tests need of `replacement`: helpers that are no part of the app.

use super::*;

impl ModelReplacements {
    /// Lets a test end an unanswered question soon.
    pub(crate) fn set_timeout(&self, timeout: Duration) {
        let ms = u64::try_from(timeout.as_millis())
            .unwrap_or(u64::MAX)
            .max(1);
        self.timeout_ms.store(ms, Ordering::Relaxed);
    }
}
