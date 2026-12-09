//! What only the tests need of `monitor`: helpers that are no part of the app.

use super::*;

impl DriveMonitor {
    pub(super) fn is_running(&self) -> bool {
        self.inner.lock().running
    }
}
