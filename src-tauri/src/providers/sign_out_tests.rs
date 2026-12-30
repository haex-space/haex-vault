//! Signing out of a subscription provider (spec 121 FR-010): only the connection goes; the row,
//! its id, its models and the program stay; a reconnect reuses the row; a busy vendor is refused.
//! What names the models stays too; `delete_cleanup_tests` covers those tables.

use crate::passwords::model::{ItemInput, KeyValueInput};
use crate::passwords::service::PasswordsService;
use std::sync::Arc;

use uuid::Uuid;

use super::connect::{write_delegate_provider, SignInTarget};
use super::delegate_credential::{self, Read, KIND_DEVICE_CODE};
use super::providers_tests::open_vault;
use super::sign_out::sign_out_in;
use super::vendor_lock;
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
    let target = SignInTarget::New {
        name: "Name".into(),
    };
    let provider = write_delegate_provider(db, vendor, &target, credentials.to_vec())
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
async fn signing_out_clears_the_credentials_and_keeps_the_row_and_its_models() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "claude", b"token").await;

    sign_out_in(&db, provider.id, || false)
        .await
        .expect("sign out");

    let after = row(&db, provider.id);
    assert_eq!(after.credentials, None, "no credential is kept");
    assert_eq!(after.id, provider.id, "the id stays");
    assert_eq!(after.adapter.as_deref(), Some("claude"));
    assert_eq!(model_names(&db, provider.id), ["model-a", "model-b"]);
    let offered = db
        .read_blocking(|r| Ok(crate::model_jobs::candidates::job_models(r).map(|m| m.len())))
        .expect("read")
        .expect("job models");
    assert_eq!(offered, 0, "a signed-out provider offers no model");
}

#[tokio::test]
async fn a_second_sign_out_is_fine_and_an_unknown_account_is_refused() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "codex", b"{}").await;
    sign_out_in(&db, provider.id, || false)
        .await
        .expect("first");
    sign_out_in(&db, provider.id, || false)
        .await
        .expect("second");

    let unknown = sign_out_in(&db, Uuid::new_v4(), || false).await;
    assert!(matches!(unknown, Err(HaexError::InvalidInput { .. })));
}

#[tokio::test]
async fn reconnecting_reuses_the_row_so_everything_keyed_to_it_stays() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "claude", b"old").await;
    sign_out_in(&db, provider.id, || false)
        .await
        .expect("sign out");

    let target = SignInTarget::Existing(provider.id);
    let again = write_delegate_provider(&db, "claude", &target, b"new".to_vec())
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
        provider.id,
        false,
    )
    .await
    .expect("save");

    sign_out_in(&db, provider.id, || false)
        .await
        .expect("sign out");

    let read = delegate_credential::read(&db, "abacusai", provider.id)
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

    let refused = sign_out_in(&db, provider.id, || true).await;
    assert!(matches!(refused, Err(HaexError::InvalidInput { .. })));
    assert_eq!(
        row(&db, provider.id).credentials.as_deref(),
        Some(&b"token"[..])
    );
    assert_eq!(model_names(&db, provider.id).len(), 2);
}

#[tokio::test]
async fn signing_out_one_account_leaves_the_other_signed_in() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let gone = connect(&db, "claude", b"token-a").await;
    let kept = connect(&db, "claude", b"token-b").await;

    sign_out_in(&db, gone.id, || false).await.expect("sign out");

    assert!(row(&db, gone.id).is_signed_out());
    assert_eq!(
        row(&db, kept.id).credentials.as_deref(),
        Some(&b"token-b"[..])
    );
}

#[tokio::test]
async fn a_sign_out_waits_for_a_connection_that_is_being_written() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "codex", b"{}").await;

    // A sign-in that persists its connection holds the vendor's lifecycle.
    let writing = vendor_lock::hold("codex").await;
    let waiting = {
        let db = db.clone();
        tokio::spawn(async move { sign_out_in(&db, provider.id, || false).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!waiting.is_finished(), "the sign-out waits");
    assert!(row(&db, provider.id).credentials.is_some());

    drop(writing);
    waiting.await.expect("join").expect("sign out");
    assert_eq!(row(&db, provider.id).credentials, None);

    // Another vendor's lifecycle is a lock of its own.
    let _other = vendor_lock::hold("claude").await;
    sign_out_in(&db, provider.id, || false)
        .await
        .expect("not held by the other vendor");
}

#[tokio::test]
async fn whether_a_request_runs_is_asked_once_the_lifecycle_is_held() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "claude", b"token").await;

    let writing = vendor_lock::hold("claude").await;
    let asked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let waiting = {
        let (db, asked) = (db.clone(), Arc::clone(&asked));
        tokio::spawn(async move {
            sign_out_in(&db, provider.id, move || {
                asked.store(true, std::sync::atomic::Ordering::SeqCst);
                false
            })
            .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(!asked.load(std::sync::atomic::Ordering::SeqCst));
    drop(writing);
    waiting.await.expect("join").expect("sign out");
    assert!(asked.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(row(&db, provider.id).credentials, None);
}

/// Spec 128 SC-002: signing out or removing one account leaves the other, for every vendor.
#[tokio::test]
async fn one_account_goes_and_the_other_stays_usable_for_every_vendor() {
    for vendor in ["claude", "codex", "abacusai"] {
        let dir = tempfile::tempdir().expect("tmp dir");
        let db = vault(dir.path());
        let mut ids = Vec::new();
        for code in ["first", "second", "third"] {
            let provider = connect(&db, vendor, code.as_bytes()).await;
            if vendor == "abacusai" {
                delegate_credential::save(&db, vendor, KIND_DEVICE_CODE, code, provider.id, false)
                    .await
                    .expect("save");
            }
            ids.push(provider.id);
        }

        sign_out_in(&db, ids[0], || false).await.expect("sign out");
        super::delete_provider_in(&db, ids[1])
            .await
            .expect("removed");

        assert!(row(&db, ids[0]).is_signed_out(), "{vendor}");
        assert_eq!(
            row(&db, ids[2]).credentials.as_deref(),
            Some(&b"third"[..]),
            "{vendor}"
        );
        if vendor == "abacusai" {
            let kept = delegate_credential::read(&db, vendor, ids[2])
                .await
                .expect("read");
            assert!(matches!(kept, Read::Ready(c) if c.secret() == "third"));
        }
    }
}

#[tokio::test]
async fn a_sign_out_that_cannot_delete_an_entry_from_before_can_be_repeated() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = vault(dir.path());
    let provider = connect(&db, "abacusai", b"").await;
    // As the version before spec 128 wrote it: no account field.
    let pair = |key: &str, value: &str| KeyValueInput {
        key: key.to_owned(),
        value: Some(value.to_owned()),
    };
    PasswordsService::new(db.clone())
        .create_owned_item(
            &delegate_credential::CALLER,
            ItemInput {
                title: Some("Delegate: Abacus AI".to_owned()),
                password: Some("device-code".to_owned()),
                tags: vec![delegate_credential::tag_of("abacusai")],
                key_values: vec![
                    pair("kind", KIND_DEVICE_CODE),
                    pair("device", delegate_credential::VAULT_SCOPE),
                ],
                ..ItemInput::default()
            },
        )
        .await
        .expect("entry");
    db.write(|tx| {
        tx.execute(
            "CREATE TRIGGER refuse_delete BEFORE DELETE ON haex_passwords_item_details \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
            haex_crdt::rusqlite::params![],
        )?;
        Ok(())
    })
    .await
    .expect("trigger");

    sign_out_in(&db, provider.id, || false)
        .await
        .expect_err("the entry cannot be deleted");

    assert!(
        !row(&db, provider.id).is_signed_out(),
        "so it can be repeated"
    );
}
