//! Integration coverage for references between entries against a real vault (spec 036, US7,
//! FR-044 to FR-049, `contracts/references.md`): reveal, copy and the single-entry read resolve; a
//! source outside a caller's scope or in the trash is absent for that caller with no hint; lists
//! for callers from outside never show a placeholder; the history keeps placeholders raw; a cycle
//! is refused on save; a missing source is allowed and marked; deleting a source for good can turn
//! the references into own values first.

// These tests read raw vault state that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods)]

use std::sync::Arc;

use haex_crdt::{Database, DatabaseConfig, SqlCipherKey, TestSigner};

use haex_lib::identity::{
    haex_migration_source, installation_id_path, HaexBootstrap, HAEX_TRIGGER_VERSION,
};
use haex_lib::passwords::access::{Caller, Grant, GrantAction, Scope};
use haex_lib::passwords::model::{
    CopyField, ItemInput, ItemPatch, KeyValueInput, Patch, SecretField, Target, TargetKind,
    TextField,
};
use haex_lib::passwords::model_references::{RefMarkKind, RefStatus};
use haex_lib::passwords::service::{Headers, PasswordsService};
use haex_lib::vault_gate::VaultGate;
use haex_lib::HaexError;

#[path = "passwords_references/cycles_and_scope.rs"]
mod cycles_and_scope;
#[path = "passwords_references/history_and_deletion.rs"]
mod history_and_deletion;
#[path = "passwords_references/resolution.rs"]
mod resolution;

const MARKER: &str = "SECRET-MARKER-REFERENCES";

struct Fixture {
    _dir: tempfile::TempDir,
    service: PasswordsService,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Database::open(DatabaseConfig {
        path: dir.path().join("vault.db"),
        key: SqlCipherKey::new("passwords-references"),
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
        .vault_db(Arc::new(db))
        .expect("open the gate");
    Fixture {
        _dir: dir,
        service: PasswordsService::new(vault_db),
    }
}

fn source_input(tag: &str) -> ItemInput {
    ItemInput {
        title: Some("Konto".to_string()),
        username: Some("anna".to_string()),
        password: Some(format!("{MARKER}-password")),
        tags: vec![tag.to_string()],
        key_values: vec![KeyValueInput {
            key: "PIN".to_string(),
            value: Some(format!("{MARKER}-pin")),
        }],
        ..ItemInput::default()
    }
}

impl Fixture {
    async fn create(&self, input: ItemInput) -> String {
        self.service
            .create_item(&Caller::User, &[], input, None)
            .await
            .expect("create")
    }

    async fn token(&self, item_id: &str, kind: RefMarkKind, key: Option<&str>) -> String {
        self.service
            .reference_token(
                &Caller::User,
                item_id.to_string(),
                kind,
                key.map(str::to_string),
            )
            .await
            .expect("token")
    }

    async fn reveal_password(&self, item_id: &str) -> Result<String, HaexError> {
        self.service
            .reveal(&Caller::User, item_id.to_string(), SecretField::Password)
            .await
            .map(|secret| secret.value.to_string())
    }

    async fn updated_at(&self, item_id: &str) -> String {
        self.service
            .get_item(&Caller::User, item_id.to_string())
            .await
            .expect("get")
            .header
            .updated_at
            .expect("token")
    }

    async fn update(&self, item_id: &str, patch: ItemPatch) -> Result<String, HaexError> {
        let token = self.updated_at(item_id).await;
        self.service
            .update_item(&Caller::User, &[], item_id.to_string(), token, patch)
            .await
    }

    /// A source tagged `src` and a target tagged `dst` whose username and password point at it.
    async fn pair(&self) -> (String, String) {
        let source = self.create(source_input("src")).await;
        let username = self.token(&source, RefMarkKind::Username, None).await;
        let password = self.token(&source, RefMarkKind::Password, None).await;
        let target = self
            .create(ItemInput {
                title: Some("Zweit".to_string()),
                username: Some(username),
                password: Some(format!("x-{password}")),
                tags: vec!["dst".to_string()],
                ..ItemInput::default()
            })
            .await;
        (source, target)
    }
}

fn outside(tags: &[&str]) -> (Caller, Vec<Grant>) {
    (
        Caller::Extension {
            id: "ext".to_string(),
        },
        vec![Grant::new(
            GrantAction::Read,
            Scope::tags(tags.iter().copied()),
        )],
    )
}
