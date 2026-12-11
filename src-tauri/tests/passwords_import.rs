//! The import through the public service with real files (spec 034, US7, SC-010, T085): the counts
//! match the source down to the trash, nothing is lost without a line in the report, wrong
//! credentials and a corrupt file change nothing, a cancel leaves nothing, and no report or error
//! carries a planted secret.

// These tests read raw vault state (counts, columns) that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

#[path = "common/chosen_files.rs"]
mod chosen_files;

use chosen_files::{chosen, Paths};

#[path = "common/kdbx_fixture.rs"]
mod kdbx_fixture;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use haex_crdt::rusqlite::params;
use haex_crdt::{Database, DatabaseConfig, SqlCipherKey, TestSigner};
use zeroize::Zeroizing;

use haex_lib::files::picked::PickedFile;
use haex_lib::identity::{
    haex_migration_source, installation_id_path, HaexBootstrap, HAEX_TRIGGER_VERSION,
};
use haex_lib::passwords::access::Caller;
use haex_lib::passwords::import::apply::{OnDuplicate, Phase, Progress};
use haex_lib::passwords::import::report::render_text;
use haex_lib::passwords::import::ImportSource;
use haex_lib::passwords::model::{AttentionKind, ImportReport};
use haex_lib::passwords::service::import::ImportRequest;
use haex_lib::passwords::service::PasswordsService;
use haex_lib::vault_gate::VaultGate;
use haex_lib::HaexError;
use kdbx_fixture::{build, KEY_FILE, MARKER, PASSWORD};

#[path = "passwords_import/formats_and_folders.rs"]
mod formats_and_folders;
#[path = "passwords_import/icons_and_permissions.rs"]
mod icons_and_permissions;
#[path = "passwords_import/keepass.rs"]
mod keepass;

struct Fixture {
    dir: tempfile::TempDir,
    db: Database,
    service: PasswordsService,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open(DatabaseConfig {
        path: dir.path().join("vault.db"),
        key: SqlCipherKey::new("passwords-import"),
        create_if_missing: true,
        bootstrap: Arc::new(HaexBootstrap::new(installation_id_path(dir.path()))),
        signature_provider: Arc::new(TestSigner::new(&uuid::Uuid::new_v4().to_string())),
        migration_source: haex_migration_source(),
        trigger_version: HAEX_TRIGGER_VERSION,
        max_transaction_bytes: haex_crdt::MAX_CRDT_TRANSACTION_BYTES,
        max_value_bytes: haex_crdt::MAX_VALUE_BYTES,
        hold_limits: haex_crdt::HoldLimits::default(),
        hold_policy: std::sync::Arc::new(haex_crdt::NoHoldPolicy),
    })
    .expect("open the vault");
    let vault_db = VaultGate::new()
        .vault_db(Arc::new(db.clone()))
        .expect("open the gate");
    Fixture {
        dir,
        db,
        service: PasswordsService::new(vault_db),
    }
}

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/passwords")
}

fn count(db: &Database, sql: &str) -> i64 {
    db.with_connection(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .expect("count")
}

fn counts(db: &Database) -> BTreeMap<String, i64> {
    db.with_connection(|conn| {
        let names: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'haex_passwords_%'")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut map = BTreeMap::new();
        for name in names {
            let n: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {name}"), [], |r| r.get(0))?;
            map.insert(name, n);
        }
        Ok(map)
    })
    .expect("counts")
}

fn keepass_file(f: &Fixture) -> (String, String) {
    let kdbx = f.dir.path().join("fixture.kdbx");
    std::fs::write(&kdbx, build().bytes).expect("write kdbx");
    let key = f.dir.path().join("fixture.key");
    std::fs::write(&key, KEY_FILE).expect("write key file");
    (
        kdbx.to_string_lossy().into_owned(),
        key.to_string_lossy().into_owned(),
    )
}

fn keepass_request(f: &Fixture, password: &str) -> ImportRequest {
    let (path, key) = keepass_file(f);
    ImportRequest {
        source: ImportSource::Keepass,
        file: PickedFile(path),
        password: Some(Zeroizing::new(password.to_string())),
        key_file: Some(PickedFile(key)),
    }
}

fn file_request(source: ImportSource, name: &str) -> ImportRequest {
    ImportRequest {
        source,
        file: chosen(&fixtures_dir().join(name)),
        password: None,
        key_file: None,
    }
}

async fn run(
    f: &Fixture,
    request: ImportRequest,
    on_duplicate: OnDuplicate,
) -> Result<ImportReport, HaexError> {
    f.service
        .import_run(
            &Caller::User,
            Paths,
            request,
            on_duplicate,
            &AtomicBool::new(false),
            &|_| {},
        )
        .await
}
