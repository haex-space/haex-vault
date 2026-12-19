//! Migration test for `0080_providers_enabled` and `0081_providers_display_name` (spec 121 FR-013, FR-014): a fresh vault
//! ends with `providers.enabled` and `providers.display_name`, and `providers` stays tracked by
//! haex-crdt.
//!
//! The upgrade from the schema before it is not tested: haex-crdt 0.6 does not open a vault built
//! from a truncated migration set (spec 118).

// These tests read `pragma_*` directly and seed rows below the CRDT write path.
#![allow(clippy::disallowed_methods)]

use super::migrations_extensions_tests::has_hlc_column;
use super::migrations_tests::{column_names, open};
use crate::identity::haex_migration_source;

#[tokio::test]
async fn migration_0080_gives_a_fresh_vault_the_enabled_and_name_columns() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "providers-enabled",
            true,
            haex_migration_source(),
        );
        let columns = column_names(&db, "providers");
        assert!(columns.iter().any(|name| name == "enabled"), "{columns:?}");
        assert!(
            columns.iter().any(|name| name == "display_name"),
            "{columns:?}"
        );
        assert!(
            has_hlc_column(&db, "providers"),
            "providers stays tracked by haex-crdt"
        );
    })
    .await
    .expect("join");
}
