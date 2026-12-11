//! Migration test for `0053_sync_rules_source_target` (spec 075): a fresh vault has the new columns
//! only. Its upgrade tests opened a vault on the schema before it, which haex-crdt 0.6 no longer
//! opens (spec 118).

use super::migrations_tests::{column_names, open};
use crate::identity::haex_migration_source;

#[tokio::test]
async fn migration_0053_gives_a_fresh_vault_the_new_columns_only() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "sync-rules-source-target-fresh",
            true,
            haex_migration_source(),
        );

        let rules = column_names(&db, "haex_sync_rules_no_sync");
        for column in [
            "source_location",
            "source_path",
            "target_location",
            "target_path",
        ] {
            assert!(rules.iter().any(|c| c == column), "{column} exists");
        }
        let files = column_names(&db, "haex_sync_rule_files_no_sync");
        for column in [
            "source_size",
            "source_mtime_ms",
            "target_size",
            "target_mtime_ms",
        ] {
            assert!(files.iter().any(|c| c == column), "{column} exists");
        }
        for column in rules.iter().chain(files.iter()) {
            assert!(
                !column.starts_with("place_a")
                    && !column.starts_with("place_b")
                    && !["a_size", "a_mtime_ms", "b_size", "b_mtime_ms"].contains(&column.as_str()),
                "{column} is an old name"
            );
        }
    })
    .await
    .expect("join");
}
