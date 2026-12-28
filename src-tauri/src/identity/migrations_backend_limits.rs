//! The migration of spec 129 (limits of an extension's backend per device).
//!
//! `extension_backend_limits` is tracked by haex-crdt, so it raises
//! [`super::migrations::HAEX_TRIGGER_VERSION`].

use std::collections::BTreeMap;

use haex_crdt::MigrationName;

/// One row per extension and device: the device's own value. The row of the nil device
/// ([`super::VAULT_SCOPE_UUID`]) is the request the user confirmed, for every device. `NULL` means
/// no value. haex-crdt wants one key column that is no foreign key, so `id` is derived
/// ([`crate::extensions::ids::backend_limits_id`]).
const BACKEND_LIMITS_0088: &str = "\
CREATE TABLE extension_backend_limits (
  id TEXT PRIMARY KEY NOT NULL,
  extension_id TEXT NOT NULL REFERENCES extensions(id) ON DELETE CASCADE,
  vault_device_uuid TEXT NOT NULL REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE,
  wall_clock_ms INTEGER,
  memory_mib INTEGER
);";

/// Adds the migration of spec 129 to the vault's migration set `m`.
pub(super) fn register(m: &mut BTreeMap<MigrationName, String>) {
    m.insert(
        MigrationName::from("0088_backend_limits"),
        BACKEND_LIMITS_0088.to_owned(),
    );
}
