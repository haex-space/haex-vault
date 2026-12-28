//! A token Codex refreshes in its run folder is kept (spec 007).

use std::sync::Arc;

use uuid::Uuid;

use super::{same_codex_account, AuthFolder, CredentialStore};
use crate::cli_tools::runtime::RunFolder;
use crate::passwords::test_support::open_test_vault;
use crate::storage::providers::{self, Provider, ProviderCapability, ProviderKind};
use crate::vault_gate::{VaultDb, VaultGate};

const OLD: &[u8] = br#"{"tokens":{"account_id":"a","refresh_token":"old"}}"#;
const NEW: &[u8] = br#"{"tokens":{"account_id":"a","refresh_token":"new"}}"#;

fn vault() -> (tempfile::TempDir, CredentialStore) {
    let (dir, database) = open_test_vault();
    let database: VaultDb = VaultGate::new()
        .vault_db(Arc::new(database))
        .expect("vault");
    let provider_id = Uuid::new_v4();
    let row = Provider {
        id: provider_id,
        kind: ProviderKind::CliDelegate,
        adapter: Some("codex".into()),
        name: "Codex".into(),
        base_url: None,
        credentials: Some(OLD.to_vec()),
        created_at: 1,
        capability: ProviderCapability::Chat,
        enabled: true,
        display_name: None,
    };
    database
        .write_blocking(|tx| providers::insert_provider(tx, &row))
        .expect("row");
    let store = CredentialStore {
        database,
        provider_id,
    };
    (dir, store)
}

fn stored(store: &CredentialStore) -> Vec<u8> {
    let id = store.provider_id;
    store
        .database
        .read_blocking(move |r| providers::get_provider(r, id))
        .expect("read")
        .and_then(|row| row.credentials)
        .expect("credentials")
}

async fn run_folder(dir: &tempfile::TempDir, store: &CredentialStore) -> AuthFolder {
    let run = RunFolder::create(&dir.path().join("run"), &dir.path().join("home")).expect("folder");
    AuthFolder::create(run, OLD.to_vec(), Some(store.clone()))
        .await
        .expect("auth.json")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refreshed_file_is_stored_when_the_run_folder_goes() {
    let (dir, store) = vault();
    let auth = run_folder(&dir, &store).await;
    std::fs::write(auth.run().path().join("auth.json"), NEW).expect("refresh");
    drop(auth);
    assert_eq!(stored(&store), NEW);

    // The next run starts with the stored file, not with the one its adapter was built with.
    let auth = run_folder(&dir, &store).await;
    let written = std::fs::read(auth.run().path().join("auth.json")).expect("auth.json");
    assert_eq!(written, NEW);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_stored_value_and_half_a_file_are_left_alone() {
    let (dir, store) = vault();
    let auth = run_folder(&dir, &store).await;
    std::fs::write(auth.run().path().join("auth.json"), br#"{"tok"#).expect("half");
    drop(auth);
    assert_eq!(stored(&store), OLD);

    let auth = run_folder(&dir, &store).await;
    let id = store.provider_id;
    store
        .database
        .write_blocking(|tx| providers::update_credentials(tx, id, b"{\"signed\":\"in\"}"))
        .expect("sign-in");
    std::fs::write(auth.run().path().join("auth.json"), NEW).expect("refresh");
    drop(auth);
    assert_eq!(stored(&store), b"{\"signed\":\"in\"}");
}

#[test]
fn only_the_same_account_counts_as_refreshed() {
    assert!(same_codex_account(OLD, NEW));
    assert!(!same_codex_account(
        OLD,
        br#"{"tokens":{"account_id":"b"}}"#
    ));
    assert!(!same_codex_account(b"{}", b"{}"));
}
