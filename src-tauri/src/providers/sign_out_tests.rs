//! Signing out of a subscription provider (spec 121 FR-010): the connection and the cached models
//! go; the row, its id and the program stay; a reconnect reuses the row; a busy vendor is refused.

use std::sync::Arc;

use uuid::Uuid;

use super::connect::write_delegate_provider;
use super::delegate_credential::{self, Read, KIND_DEVICE_CODE, VAULT_SCOPE};
use super::providers_tests::open_vault;
use super::sign_out::sign_out_in;
use crate::error::HaexError;
use crate::storage::models::{self as models_store, IntegrityStatus, ModelRow, SourceKind};
use crate::storage::providers::{self as store, Provider};
use crate::vault_gate::{VaultDb, VaultGate};

fn vault(dir: &std::path::Path) -> VaultDb {
    VaultGate::new()
        .vault_db(Arc::clone(&open_vault(dir)))
        .expect("open gate")
}

fn model(provider: &Provider, name: &str) -> ModelRow {
    ModelRow {
        id: format!("{}:{name}", provider.id),
        provider_id: provider.id,
        name: name.to_owned(),
        context_window: None,
        fetched_at: Some(1),
        tokenizer_repo: None,
        hf_repo: None,
        hf_filename: None,
        hf_revision: None,
        hf_revision_ref: None,
        file_sha256: None,
        integrity_status: IntegrityStatus::Unknown,
        source_kind: SourceKind::Provider,
        capabilities: None,
    }
}

async fn connect(db: &VaultDb, vendor: &str, credentials: &[u8]) -> Provider {
    let provider = write_delegate_provider(db, vendor, "Name".into(), credentials.to_vec())
        .await
        .expect("connect");
    let rows = vec![model(&provider, "model-a"), model(&provider, "model-b")];
    let id = provider.id;
    db.write(move |tx| models_store::replace_provider_models(tx, id, &rows))
        .await
        .expect("models");
    provider
}

fn row(db: &VaultDb, id: Uuid) -> Provider {
    db.read_blocking(move |r| store::get_provider(r, id))
        .expect("read")
        .expect("the row stays")
}

fn model_names(db: &VaultDb, id: Uuid) -> Vec<String> {
    db.read_blocking(move |r| models_store::list_models_by_provider(r, id))
        .expect("read")
        .into_iter()
        .map(|m| m.name)
        .collect()
}

#[tokio::test]
async fn signing_out_clears_the_credentials_and_the_models_and_keeps_the_row() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "claude", b"token").await;

    sign_out_in(&db, "claude", false).await.expect("sign out");

    let after = row(&db, provider.id);
    assert_eq!(after.credentials, None, "no credential is kept");
    assert_eq!(after.id, provider.id, "the id stays");
    assert_eq!(after.adapter.as_deref(), Some("claude"));
    assert!(
        model_names(&db, provider.id).is_empty(),
        "no model is offered"
    );
}

#[tokio::test]
async fn a_second_sign_out_and_a_vendor_that_was_never_connected_are_fine() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    connect(&db, "codex", b"{}").await;
    sign_out_in(&db, "codex", false).await.expect("first");
    sign_out_in(&db, "codex", false).await.expect("second");
    sign_out_in(&db, "claude", false)
        .await
        .expect("never connected");
}

#[tokio::test]
async fn reconnecting_reuses_the_row_so_everything_keyed_to_it_stays() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "claude", b"old").await;
    sign_out_in(&db, "claude", false).await.expect("sign out");

    let again = write_delegate_provider(&db, "claude", "Name".into(), b"new".to_vec())
        .await
        .expect("reconnect");
    assert_eq!(again.id, provider.id);
    assert_eq!(
        row(&db, provider.id).credentials.as_deref(),
        Some(&b"new"[..])
    );
}

#[tokio::test]
async fn abacus_loses_its_entry_of_the_password_manager_too() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "abacusai", b"").await;
    delegate_credential::save(
        &db,
        "abacusai",
        KIND_DEVICE_CODE,
        "device-code",
        VAULT_SCOPE,
    )
    .await
    .expect("save");

    sign_out_in(&db, "abacusai", false).await.expect("sign out");

    let read = delegate_credential::read(&db, "abacusai", VAULT_SCOPE)
        .await
        .expect("read");
    assert!(matches!(read, Read::Missing), "the entry is gone");
    assert_eq!(row(&db, provider.id).credentials, None);
}

#[tokio::test]
async fn a_busy_vendor_is_refused_and_nothing_changes() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "claude", b"token").await;

    let refused = sign_out_in(&db, "claude", true).await;
    assert!(matches!(refused, Err(HaexError::InvalidInput { .. })));
    assert_eq!(
        row(&db, provider.id).credentials.as_deref(),
        Some(&b"token"[..])
    );
    assert_eq!(model_names(&db, provider.id).len(), 2);

    let unknown = sign_out_in(&db, "nope", false).await;
    assert!(matches!(unknown, Err(HaexError::InvalidInput { .. })));
}
