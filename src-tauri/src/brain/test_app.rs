//! What the tests of the passes in the background share: an app with an open vault that is one of
//! two synchronised devices, rows written to it, and waiting for a pass.

use std::time::Duration;

use haex_crdt::rusqlite::{params, ToSql};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::utils::config::{AppDirectoriesOverride, AppDirectoryOverrides};
use tauri::{AppHandle, Manager};

use crate::state::{ActiveInstanceHandle, AppState};
use crate::storage::query::Query;
use crate::sync::test_support::Device;
use crate::vault_gate::VaultGate;

pub const VAULT: &str = "Wissen";

/// An app whose open vault is the one of `device`.
pub fn app(device: &Device) -> AppHandle<MockRuntime> {
    let mut context = mock_context(noop_assets());
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Directories(AppDirectoryOverrides {
            local_data: Some(device.dir().to_path_buf()),
            ..Default::default()
        }));
    let app = mock_builder()
        .manage(AppState::new(VaultGate::new()))
        .build(context)
        .expect("mock app")
        .handle()
        .clone();
    app.state::<AppState>()
        .install(
            ActiveInstanceHandle {
                name: VAULT.to_owned(),
                database: device.database(),
            },
            || Ok(()),
        )
        .expect("install the test vault");
    app
}

pub fn write(device: &Device, statements: &[(&str, &[&str])]) {
    device
        .db()
        .write(|tx| {
            for (sql, values) in statements {
                let values: Vec<&dyn ToSql> =
                    values.iter().map(|value| value as &dyn ToSql).collect();
                tx.execute(sql, &values)?;
            }
            Ok(())
        })
        .expect("write rows of the knowledge base");
}

pub fn count(device: &Device, rows: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {rows}");
    crate::storage::query::read(device.db(), |r| {
        r.query_row(&sql, params![], |row| row.get(0))
    })
    .expect("count")
    .expect("a count is one row")
}

pub async fn until(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("in time: {what}"));
}
