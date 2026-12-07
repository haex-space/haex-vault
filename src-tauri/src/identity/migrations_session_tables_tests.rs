//! Migration 0020, which gives a vault the session tables and drops the older ones.

use super::*;

#[tokio::test]
async fn migration_0020_gives_a_fresh_vault_the_session_tables_only() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = open(
            dir.path(),
            "wm-session-migration-fresh",
            true,
            haex_migration_source(),
        );
        assert_current_schema(&db);
        assert_eq!(delete_markers_for_legacy_tables(&db), 0);
    })
    .await
    .expect("join");
}

#[tokio::test]
async fn migration_0020_drops_populated_spec_015_tables_without_delete_markers() {
    tokio::task::spawn_blocking(|| {
        let dir = tempfile::tempdir().expect("tempdir");

        // First open: the schema before 0020, with a saved spec 015 session.
        {
            let db = open(
                dir.path(),
                "wm-session-migration-upgrade",
                true,
                migration_source_before("0020_wm_session_no_sync"),
            );
            let device = device_of(&db, dir.path()).to_string();
            db.with_connection(|conn| {
                conn.execute(
                    "INSERT INTO workspaces (vault_device_uuid, workspace_id, position, haex_hlc_no_sync) \
                     VALUES (?1, 'ws-1', 0, current_hlc())",
                    params![device],
                )?;
                conn.execute(
                    "INSERT INTO shell_windows \
                     (vault_device_uuid, window_id, workspace_id, x, y, width, height, \
                      is_minimized, is_maximized, stack_order, active_tab_id, haex_hlc_no_sync) \
                     VALUES (?1, 'win-1', 'ws-1', 0, 0, 800, 600, 0, 0, 1, 'tab-1', current_hlc())",
                    params![device],
                )?;
                conn.execute(
                    "INSERT INTO shell_window_tabs \
                     (vault_device_uuid, tab_id, window_id, app_id, position, haex_hlc_no_sync) \
                     VALUES (?1, 'tab-1', 'win-1', 'system.chat', 0, current_hlc())",
                    params![device],
                )?;
                Ok(())
            })
            .expect("save a spec 015 session");
            assert_eq!(delete_markers_for_legacy_tables(&db), 0);
        }

        // Second open: the current build applies 0020 on top.
        let db = open(
            dir.path(),
            "wm-session-migration-upgrade",
            false,
            haex_migration_source(),
        );
        assert_current_schema(&db);
        assert_eq!(
            delete_markers_for_legacy_tables(&db),
            0,
            "DROP TABLE must not write delete markers that would sync to other devices"
        );
    })
    .await
    .expect("join");
}
