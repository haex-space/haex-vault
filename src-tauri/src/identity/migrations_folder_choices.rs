//! The migration of spec 131: the folder each extension was last let read on this device.
//!
//! The table is `_no_sync` (a path means nothing on another device), so
//! [`super::migrations::HAEX_TRIGGER_VERSION`] stays.

use std::collections::BTreeMap;

use haex_crdt::MigrationName;

const FOLDER_CHOICES_0089: &str = "\
CREATE TABLE extension_folder_choices_no_sync (
  extension_id TEXT PRIMARY KEY NOT NULL,
  path TEXT NOT NULL
);";

/// Adds the migration of spec 131 to the vault's migration set `m`.
pub(super) fn register(m: &mut BTreeMap<MigrationName, String>) {
    m.insert(
        MigrationName::from("0089_extension_folder_choices"),
        FOLDER_CHOICES_0089.to_owned(),
    );
}
