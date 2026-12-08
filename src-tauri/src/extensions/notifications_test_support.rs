//! What only the tests need of `notifications`: helpers that are no part of the app.

use super::*;

impl NotificationState {
    /// An open notification of `extension_id` without a system behind it (tests elsewhere).
    pub(crate) fn open_for_test(&self, extension_id: Uuid) -> String {
        let id = Uuid::new_v4().to_string();
        self.admit(extension_id, &id, None);
        id
    }
}
