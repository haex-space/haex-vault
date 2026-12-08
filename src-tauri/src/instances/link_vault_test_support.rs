//! What only the tests need of `link_vault`: helpers that are no part of the app.

use super::*;

impl LinkVault {
    /// A link vault over an open database, for tests of what runs on it.
    pub(crate) fn from_parts(
        name: &str,
        db: Arc<Database>,
        keys: DeviceKeys,
        db_path: PathBuf,
    ) -> Self {
        Self {
            name: name.to_string(),
            db,
            keys,
            pending_marker: get_pending_marker_path(&db_path),
            db_path,
        }
    }
}
