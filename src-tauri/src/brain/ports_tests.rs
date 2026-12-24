//! The port adapters of the brain against a real temporary vault and a mock app whose data folder
//! is the vault's folder (haex-brain T067).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use brain_core::error::PortError;
use brain_core::ids::BlobId;
use brain_core::settings::Settings;
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::utils::config::{AppDirectoriesOverride, AppDirectoryOverrides};
use tauri::AppHandle;
use uuid::Uuid;

use super::{clear_staging_for_open, open, Ports};
use crate::brain::settings;
use crate::identity::{installation_id_path, read_or_mint_installation_uuid, VAULT_SCOPE_UUID};
use crate::instances::vault_paths::VaultPaths;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::storage::query::Query;
use crate::vault_gate::{VaultDb, VaultGate};

const VAULT: &str = "Wissen";

struct Fixture {
    dir: tempfile::TempDir,
    db: VaultDb,
    app: AppHandle<MockRuntime>,
}

fn fixture() -> Fixture {
    let (dir, database) = open_test_vault();
    let db = VaultGate::new()
        .vault_db(Arc::new(database))
        .expect("a vault handle");
    let mut context = mock_context(noop_assets());
    context.config_mut().app.app_directories_override =
        Some(AppDirectoriesOverride::Directories(AppDirectoryOverrides {
            local_data: Some(dir.path().to_path_buf()),
            ..Default::default()
        }));
    let app = mock_builder()
        .build(context)
        .expect("mock app")
        .handle()
        .clone();
    Fixture { dir, db, app }
}

async fn ports(f: &Fixture) -> Ports {
    open(&f.app, &f.db, VAULT).await.expect("the ports")
}

/// This installation's row in `known_devices`, as the vault registered it when it opened.
fn registered_device(f: &Fixture) -> Uuid {
    let installation =
        read_or_mint_installation_uuid(&installation_id_path(f.dir.path())).expect("installation");
    f.db.read_blocking(move |q| known_devices::get_vault_device_uuid(q, installation))
        .expect("read")
        .expect("this device is registered")
}

/// Every row of every table, as text.
fn tables(db: &VaultDb) -> BTreeMap<String, Vec<String>> {
    db.read_blocking(|q| {
        let names: Vec<String> = q.query_map(
            "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
            &[],
            |row| row.get(0),
        )?;
        let mut all = BTreeMap::new();
        for name in names {
            let mut rows = q.query_map(&format!("SELECT * FROM \"{name}\""), &[], |row| {
                (0..row.as_ref().column_count())
                    .map(|index| row.get_ref(index).map(|value| format!("{value:?}")))
                    .collect::<haex_crdt::rusqlite::Result<Vec<_>>>()
                    .map(|values| values.join("|"))
            })?;
            rows.sort();
            all.insert(name, rows);
        }
        Ok(all)
    })
    .expect("the tables")
}

fn files(root: &Path) -> BTreeSet<PathBuf> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .map(|entry| entry.expect("an entry"))
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .collect()
}

#[tokio::test]
async fn a_full_copy_is_written_only_under_brain_and_touches_no_table() {
    let f = fixture();
    let ports = ports(&f).await;
    let blobs = ports.env().blobs;
    let brain = VaultPaths::new(f.dir.path()).brain(VAULT);
    let rows_before = tables(&f.db);
    let files_before = files(f.dir.path());

    let id = blobs.put(b"%PDF-1.7 Pendel").expect("put");

    assert_eq!(id, BlobId::of(b"%PDF-1.7 Pendel"));
    let added: Vec<_> = files(f.dir.path())
        .difference(&files_before)
        .cloned()
        .collect();
    assert_eq!(added, vec![brain.join(id.as_str())]);
    assert_eq!(blobs.get(&id).expect("get"), b"%PDF-1.7 Pendel");
    assert!(blobs.exists(&id).expect("exists"));
    assert_eq!(tables(&f.db), rows_before, "the write touched a table");

    blobs.delete(&id).expect("delete");
    assert_eq!(files(f.dir.path()), files_before);
    assert!(!blobs.exists(&id).expect("exists"));
    assert!(matches!(blobs.get(&id), Err(PortError::NotFound { .. })));
    assert!(matches!(blobs.delete(&id), Err(PortError::NotFound { .. })));
    assert_eq!(tables(&f.db), rows_before, "the removal touched a table");
}

#[tokio::test]
async fn clearing_staging_on_open_removes_interrupted_writes() {
    let f = fixture();
    let staging = VaultPaths::new(f.dir.path()).brain(VAULT).join(".staging");
    std::fs::create_dir_all(&staging).expect("staging directory");
    std::fs::write(staging.join("abandoned"), b"partial blob").expect("partial write");

    clear_staging_for_open(&VaultPaths::new(f.dir.path()), VAULT).expect("clear staging");

    assert!(!staging.exists());
}

#[tokio::test]
async fn rebuilding_ports_preserves_a_live_staging_file() {
    let f = fixture();
    let staging = VaultPaths::new(f.dir.path()).brain(VAULT).join(".staging");
    std::fs::create_dir_all(&staging).expect("staging directory");
    let active = staging.join("active-write");
    std::fs::write(&active, b"in flight").expect("active write");

    let _ports = ports(&f).await;

    assert_eq!(
        std::fs::read(active).expect("active staging file"),
        b"in flight"
    );
}

#[tokio::test]
async fn env_device_is_this_devices_registered_vault_device_uuid() {
    let f = fixture();
    let registered = registered_device(&f);
    assert_ne!(registered, VAULT_SCOPE_UUID);

    let ports = ports(&f).await;

    assert_eq!(ports.env().device, registered.to_string());
}

#[tokio::test]
async fn sources_are_permitted_by_the_vault_wide_settings() {
    let f = fixture();
    let chosen = Settings {
        permitted_sources: vec!["https://developer.mozilla.org".to_owned()],
        ..Settings::default()
    };
    settings::set(&f.db, Settings::default(), chosen.clone())
        .await
        .expect("set");

    let ports = ports(&f).await;
    let env = ports.env();

    assert_eq!(env.settings, &chosen);
    assert!(env
        .permit
        .is_permitted("https://developer.mozilla.org")
        .expect("permit"));
    assert!(!env
        .permit
        .is_permitted("https://example.org")
        .expect("permit"));
}
