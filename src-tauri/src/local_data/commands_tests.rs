#![allow(clippy::disallowed_methods)]

use std::sync::Arc;

use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri::utils::config::{AppDirectoriesOverride, AppDirectoryOverrides};
use tauri::{AppHandle, Manager};

use super::barrier;
use super::clear::authorize;
use super::clear_all_tests::count;
use super::commands::local_data_clear_all;
use super::folders::LocalFolder;
use super::list_tests::{fixture, insert_rows, write, Fixture, VAULT};
use super::report::LocalDataReport;
use crate::chat::session::ChatState;
use crate::state::{ActiveInstanceHandle, AppState};
use crate::vault_gate::VaultGate;

fn app(f: &Fixture) -> AppHandle<tauri::test::MockRuntime> {
    let mut context = mock_context(noop_assets());
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Directories(AppDirectoryOverrides {
            local_data: Some(f.roots.vaults.root().to_path_buf()),
            cache: Some(f.roots.app_cache.clone()),
            ..Default::default()
        }));
    let app = mock_builder()
        .manage(AppState::new(VaultGate::new()))
        .manage(ChatState::new())
        .build(context)
        .expect("mock app")
        .handle()
        .clone();
    app.state::<AppState>()
        .install(
            ActiveInstanceHandle {
                name: VAULT.to_owned(),
                database: Arc::clone(&f.db),
            },
            || Ok(()),
        )
        .expect("install the test vault");
    app
}

fn table_rows(f: &Fixture, table: &str) -> Vec<String> {
    f.db.with_connection(|conn| {
        let mut statement = conn.prepare(&format!("SELECT * FROM \"{table}\" ORDER BY 1"))?;
        let columns = statement.column_count();
        let rows = statement.query_map([], |row| {
            (0..columns)
                .map(|index| row.get_ref(index).map(|value| format!("{value:?}")))
                .collect::<haex_crdt::rusqlite::Result<Vec<_>>>()
                .map(|values| values.join("|"))
        })?;
        Ok(rows.collect::<haex_crdt::rusqlite::Result<Vec<_>>>()?)
    })
    .expect("rows")
}

fn clear_all(
    app: &AppHandle<tauri::test::MockRuntime>,
    kind_ids: Vec<String>,
    include_shared: bool,
) -> Vec<LocalDataReport> {
    let state = app.state::<AppState>();
    let chat = app.state::<ChatState>();
    tauri::async_runtime::block_on(local_data_clear_all(
        app.clone(),
        state,
        chat,
        kind_ids,
        include_shared,
    ))
    .expect("the clear-all command")
}

#[test]
fn the_command_deletes_the_confirmed_kinds_and_leaves_every_protected_row() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 20, "agent");
        insert_rows(conn, "wm_sessions_no_sync", 3, "window");
        for (table, _) in super::registry::TABLES.iter().copied().filter(|(_, kind)| {
            super::registry::kind_def(kind)
                .is_some_and(|definition| definition.class == super::Class::Protected)
        }) {
            insert_rows(conn, table, 1, "protected");
        }
        Ok(())
    })
    .expect("fill");
    let protected: Vec<_> = super::registry::TABLES
        .iter()
        .copied()
        .filter(|(_, kind)| {
            super::registry::kind_def(kind)
                .is_some_and(|definition| definition.class == super::Class::Protected)
        })
        .map(|(table, _)| (table, table_rows(&f, table)))
        .collect();
    assert!(protected.iter().all(|(_, rows)| !rows.is_empty()));

    let app = app(&f);
    let reports = clear_all(
        &app,
        vec![
            "agent-log".to_owned(),
            "window-session".to_owned(),
            "device-keys".to_owned(),
        ],
        false,
    );

    assert_eq!(
        reports
            .iter()
            .map(|report| report.kind_id.as_str())
            .collect::<Vec<_>>(),
        ["agent-log", "window-session"],
        "a protected id the confirmation named is refused before anything runs"
    );
    assert_eq!(count(&f, "haex_mcp_agent_log_no_sync"), 0);
    assert_eq!(count(&f, "wm_sessions_no_sync"), 0);
    for (table, before) in &protected {
        assert_eq!(&table_rows(&f, table), before, "{table} keeps every row");
    }
}

#[test]
fn a_kind_not_named_in_the_confirmation_is_not_deleted() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 20, "agent");
        insert_rows(conn, "wm_sessions_no_sync", 3, "window");
        Ok(())
    })
    .expect("fill");

    let app = app(&f);
    let reports = clear_all(&app, vec!["window-session".to_owned()], false);

    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(count(&f, "wm_sessions_no_sync"), 0);
    assert_eq!(
        count(&f, "haex_mcp_agent_log_no_sync"),
        20,
        "a kind that gained data after the dialog opened keeps its rows"
    );
}

#[test]
fn the_command_clears_shared_data_and_reports_a_busy_kind() {
    let f = fixture();
    f.db.with_connection(|conn| {
        insert_rows(conn, "haex_mcp_agent_log_no_sync", 20, "agent");
        insert_rows(conn, "wm_sessions_no_sync", 3, "window");
        Ok(())
    })
    .expect("fill");
    let thumbnails = LocalFolder::Thumbnails
        .path(&f.roots)
        .expect("thumbnails")
        .join("t.png");
    write(&thumbnails, 4096);
    let target = authorize("window-session").expect("clearable");
    let _busy = barrier::begin(&target.kind).expect("busy barrier");
    let app = app(&f);

    let reports = clear_all(
        &app,
        vec![
            "agent-log".to_owned(),
            "window-session".to_owned(),
            "cache".to_owned(),
        ],
        true,
    );

    assert_eq!(
        reports
            .iter()
            .map(|report| report.kind_id.as_str())
            .collect::<Vec<_>>(),
        ["agent-log", "window-session", "cache"]
    );
    assert_eq!(count(&f, "haex_mcp_agent_log_no_sync"), 0);
    assert_eq!(count(&f, "wm_sessions_no_sync"), 3);
    assert!(!thumbnails.exists());
    let busy = reports
        .iter()
        .find(|report| report.kind_id == "window-session")
        .expect("busy report");
    assert_eq!(busy.left.len(), 1);
    assert_eq!(busy.left[0].what, "window-session");
    assert!(!busy.left[0].why.is_empty());
}
