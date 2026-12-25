//! Permanent removals are carried out after the vault opened and after a sync (haex-brain FR-061),
//! with the vault's own sync between two devices and its change announcements.

use std::time::Duration;

use brain_core::ids::BlobId;
use brain_core::ports::BlobPort;
use haex_crdt::rusqlite::{params, ToSql};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::utils::config::{AppDirectoriesOverride, AppDirectoryOverrides};

use super::*;
use crate::state::ActiveInstanceHandle;
use crate::storage::query::Query;
use crate::sync::test_support::Device;
use crate::vault_gate::VaultGate;

const VAULT: &str = "Wissen";
const COPY: &[u8] = b"Der Inhalt der Quelle.";

/// An app whose open vault is the one of `device`.
fn app(device: &Device) -> AppHandle<MockRuntime> {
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

fn write(device: &Device, statements: &[(&str, &[&str])]) {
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

const EXTRACTION: &str = "INSERT INTO source_extraction
    (id, source_version_id, text_hash, extractor_version, normalizer_version)
    VALUES (?1, 'v1', ?2, 'plain/1', 'norm/1')";

fn count(device: &Device, rows: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {rows}");
    crate::storage::query::read(device.db(), |r| {
        r.query_row(&sql, params![], |row| row.get(0))
    })
    .expect("count")
    .expect("a count is one row")
}

async fn until(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("in time: {what}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removals_are_carried_out_after_opening_and_after_a_sync() {
    let (local, remote) = (Device::new(), Device::new());
    let (first, later) = ("a".repeat(64), "b".repeat(64));
    write(
        &remote,
        &[
            (
                "INSERT INTO source (id, origin_id, locator, kind, type, license_status)
                 VALUES ('s1', 'o1', 'file:a.txt', 'primary', 'text_file', 'unknown')",
                &[],
            ),
            (
                "INSERT INTO source_version (id, source_id, archive_hash, byte_size, retrieved_at,
                                             retrieved_from, acquired_on_device)
                 VALUES ('v1', 's1', ?1, 3, '2026-01-01T00:00:00Z', 'file:a.txt', 'dev')",
                &[&first],
            ),
            (EXTRACTION, &["x1", &first]),
        ],
    );
    local.pull_from(&remote);
    let app = app(&local);
    let blobs = VaultBlobs::new(&vault_paths(&app).expect("paths"), VAULT);
    let copy = blobs.put(COPY).expect("a full copy on this device");
    // The version was removed, on this device or on another one, before the vault opened.
    write(
        &local,
        &[
            (
                "INSERT INTO removed_content (id, kind, removed_at, reason)
                 VALUES ('v1', 'source_version', '2026-01-02T00:00:00Z', 'asked')",
                &[],
            ),
            (
                "INSERT INTO removed_content_blob (id, removed_content_id, sha256)
                 VALUES ('rb1', 'v1', ?1)",
                &[copy.as_str()],
            ),
        ],
    );

    let gone = |id: &BlobId| !blobs.exists(id).expect("look for the file");
    crate::vault_events::start_for_active_instance(&app, &app.state::<AppState>());
    watch_settled(&app, Duration::from_millis(50));
    until("the file and the rows go after opening", || {
        gone(&copy)
            && count(&local, "source_version") == 0
            && count(&local, "source_extraction") == 0
    })
    .await;

    // The other device does not know of the removal yet and extracts the version again.
    write(&remote, &[(EXTRACTION, &["x2", &later])]);
    local.pull_from(&remote);
    until("the late row goes after the sync", || {
        count(&local, "source_extraction") == 0
            && count(&local, "removed_content WHERE id = 'x2'") == 1
    })
    .await;

    app.state::<AppState>().gate().request_close();
}
