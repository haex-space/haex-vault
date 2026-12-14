//! Integration coverage for the access rules of the password manager against a real vault (spec
//! 034, US6, `contracts/access.md`): lists carry no secret for anyone, a read grant for a tag
//! reaches only the entries with that tag, a write grant cannot write an entry out of its scope or
//! into another's, tags outside the scope survive an update, the built-in agent sees titles only,
//! and an entry in the trash does not exist for callers from outside.

// These tests read raw vault state that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

use std::sync::Arc;

use haex_crdt::{Database, DatabaseConfig, SqlCipherKey, TestSigner};

use haex_lib::identity::{
    haex_migration_source, installation_id_path, HaexBootstrap, HAEX_TRIGGER_VERSION,
};
use haex_lib::passwords::access::{Caller, Grant, GrantAction, Scope};
use haex_lib::passwords::model::{ItemInput, ItemPatch, KeyValueInput, Patch};
use haex_lib::passwords::service::{Headers, PasswordsService};
use haex_lib::vault_gate::VaultGate;
use haex_lib::HaexError;

#[path = "passwords_access/agent_search.rs"]
mod agent_search;
#[path = "passwords_access/delete_restore_and_totp.rs"]
mod delete_restore_and_totp;
#[path = "passwords_access/grants_and_scope.rs"]
mod grants_and_scope;
#[path = "passwords_access/writes.rs"]
mod writes;

const MARKER: &str = "SECRET-MARKER-ACCESS";

struct Fixture {
    _dir: tempfile::TempDir,
    db: Database,
    service: PasswordsService,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open(DatabaseConfig {
        path: dir.path().join("vault.db"),
        key: SqlCipherKey::new("passwords-access"),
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

fn tags(list: &[&str]) -> Vec<String> {
    list.iter().map(|t| t.to_string()).collect()
}

fn entry(title: &str, tag_names: &[&str]) -> ItemInput {
    ItemInput {
        title: Some(title.to_string()),
        username: Some(format!("user-of-{title}")),
        url: Some(format!("https://{title}.example.invalid")),
        password: Some(format!("{MARKER}-password-{title}")),
        note: Some(format!("{MARKER}-note-{title}")),
        otp_secret: Some("JBSWY3DPEHPK3PXP".to_string()),
        tags: tags(tag_names),
        key_values: vec![KeyValueInput {
            key: "PIN".to_string(),
            value: Some(format!("{MARKER}-pin-{title}")),
        }],
        ..ItemInput::default()
    }
}

struct Seeded {
    s3: String,
    bank: String,
    both: String,
    untagged: String,
}

async fn seed(f: &Fixture) -> Seeded {
    let create = |input: ItemInput| async {
        f.service
            .create_item(&Caller::User, &[], input, None)
            .await
            .expect("seed")
    };
    Seeded {
        s3: create(entry("s3", &["s3"])).await,
        bank: create(entry("bank", &["bank"])).await,
        both: create(entry("both", &["s3", "bank"])).await,
        untagged: create(entry("plain", &[])).await,
    }
}

fn read_grant(tag: &str) -> Vec<Grant> {
    vec![Grant::new(GrantAction::Read, Scope::tags([tag]))]
}

fn write_grant(tag: &str) -> Vec<Grant> {
    vec![Grant::new(GrantAction::ReadWrite, Scope::tags([tag]))]
}

fn outside_callers() -> Vec<Caller> {
    vec![
        Caller::Extension {
            id: "ext".to_string(),
        },
        Caller::ExternalAgent {
            id: "agent".to_string(),
        },
        Caller::Internal { feature: "test" },
        // Spec 049: a browser extension through the External Bridge.
        Caller::BrowserClient {
            id: "3f1c0000000000000000000000000000".to_string(),
        },
    ]
}

fn items_of(headers: Headers) -> Vec<haex_lib::passwords::model::ItemHeader> {
    match headers {
        Headers::Items(items) => items,
        Headers::Agent(_) => panic!("expected item headers"),
    }
}

fn id_target(id: &str) -> haex_lib::passwords::model::Target {
    haex_lib::passwords::model::Target {
        kind: haex_lib::passwords::model::TargetKind::Item,
        id: id.to_string(),
    }
}
