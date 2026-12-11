//! The import from haex-vault 2.x (Legacy) (spec 037): every row of the mapping contract arrives (SC-001), the
//! vault file and its `-wal` are never touched (SC-002), every failure explains itself and writes
//! nothing, a cancel leaves nothing, and a second run adds no folder, tag, passkey or preset
//! (SC-003).

// These tests read raw vault state (counts, columns) that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

#[path = "common/chosen_files.rs"]
mod chosen_files;

use chosen_files::{chosen, Paths};

#[path = "common/kdbx_fixture.rs"]
mod kdbx_fixture;
#[path = "common/legacy_haex_vault_fixture.rs"]
mod legacy_haex_vault_fixture;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use haex_crdt::{Database, DatabaseConfig, SqlCipherKey, TestSigner};
use zeroize::Zeroizing;

use haex_lib::identity::{
    haex_migration_source, installation_id_path, HaexBootstrap, HAEX_TRIGGER_VERSION,
};
use haex_lib::passwords::access::Caller;
use haex_lib::passwords::import::apply::{OnDuplicate, Phase, Progress};
use haex_lib::passwords::import::legacy_haex_vault;
use haex_lib::passwords::import::report::render_text;
use haex_lib::passwords::import::{Credentials, IconRef, ImportModel, ImportSource};
use haex_lib::passwords::model::{AttentionKind, ImportReport};
use haex_lib::passwords::service::import::ImportRequest;
use haex_lib::passwords::service::PasswordsService;
use haex_lib::vault_gate::VaultGate;
use haex_lib::HaexError;
use legacy_haex_vault_fixture::{
    build, build_with_wal, create_schema, open, sha256_files, sha256_hex, ATTACHMENT,
    HISTORY_ATTACHMENT, ICON, MARKER, PASSWORD, WAL_TITLE,
};

#[path = "passwords_import_legacy_haex_vault/contract.rs"]
mod contract;
#[path = "passwords_import_legacy_haex_vault/entry_contents.rs"]
mod entry_contents;
#[path = "passwords_import_legacy_haex_vault/unreadable_sources_and_reruns.rs"]
mod unreadable_sources_and_reruns;

struct Fixture {
    _dir: tempfile::TempDir,
    db: Database,
    service: PasswordsService,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open(DatabaseConfig {
        path: dir.path().join("vault.db"),
        key: SqlCipherKey::new("passwords-import-legacy-haex-vault"),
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
        _dir: dir,
        db,
        service: PasswordsService::new(vault_db),
    }
}

fn count(db: &Database, sql: &str) -> i64 {
    db.with_connection(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .expect("count")
}

fn text(db: &Database, sql: &str) -> Option<String> {
    db.with_connection(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .expect("text")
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

fn request(path: &Path, password: &str) -> ImportRequest {
    ImportRequest {
        source: ImportSource::LegacyHaexVault,
        file: chosen(path),
        password: Some(Zeroizing::new(password.to_string())),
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

fn read_model(path: &Path) -> ImportModel {
    let credentials = Credentials {
        password: Some(Zeroizing::new(PASSWORD.to_string())),
        key_file: None,
    };
    legacy_haex_vault::read(path, &credentials)
        .expect("read")
        .model
}

fn reason(result: Result<impl Sized, HaexError>) -> String {
    match result {
        Err(HaexError::PasswordsImportFailed { reason }) => reason,
        Err(other) => panic!("unexpected error {other:?}"),
        Ok(_) => panic!("expected a failure"),
    }
}

fn source_dir() -> tempfile::TempDir {
    tempfile::tempdir().expect("source dir")
}

// --- US1: the model ------------------------------------------------------------------------------
