//! The switch and the display name of a provider (spec 121 FR-013, FR-014).

use std::sync::Arc;

use uuid::Uuid;

use super::provider_settings::{set_display_name_in, set_enabled_in, DISPLAY_NAME_MAX_CHARS};
use super::providers_tests::open_vault;
use crate::error::HaexError;
use crate::storage::providers::{self as store, Provider, ProviderCapability, ProviderKind};
use crate::vault_gate::{VaultDb, VaultGate};

fn provider() -> Provider {
    Provider {
        id: Uuid::new_v4(),
        kind: ProviderKind::ApiKey,
        adapter: Some("anthropic".into()),
        name: "Anthropic".into(),
        base_url: Some("https://api.anthropic.com".into()),
        credentials: Some(b"sk-test".to_vec()),
        created_at: 1,
        capability: ProviderCapability::Chat,
        enabled: true,
        display_name: None,
    }
}

fn vault(dir: &std::path::Path, row: &Provider) -> VaultDb {
    let db = VaultGate::new()
        .vault_db(Arc::clone(&open_vault(dir)))
        .expect("open gate");
    let row = row.clone();
    db.write_blocking(move |tx| store::insert_provider(tx, &row).map(|_| ()))
        .expect("insert");
    db
}

fn read(db: &VaultDb, id: Uuid) -> Provider {
    db.read_blocking(move |r| store::get_provider(r, id))
        .expect("read")
        .expect("the row exists")
}

#[tokio::test]
async fn a_new_row_is_on_and_has_no_display_name() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let row = provider();
    let db = vault(dir.path(), &row);
    let stored = read(&db, row.id);
    assert!(stored.enabled);
    assert_eq!(stored.display_name, None);
    assert_eq!(stored.shown_name(), "Anthropic");
}

#[tokio::test]
async fn switching_off_and_on_changes_nothing_else_of_the_row() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let row = provider();
    let db = vault(dir.path(), &row);

    set_enabled_in(&db, row.id, false).await.expect("off");
    let off = read(&db, row.id);
    assert!(!off.enabled);
    assert_eq!(off.credentials, row.credentials, "the key is kept");
    assert_eq!(off.base_url, row.base_url);
    assert_eq!(off.name, row.name);

    set_enabled_in(&db, row.id, true).await.expect("on");
    assert!(read(&db, row.id).enabled);
}

#[tokio::test]
async fn a_display_name_is_shown_and_an_empty_one_clears_it() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let row = provider();
    let db = vault(dir.path(), &row);

    set_display_name_in(&db, row.id, Some("  Work account  ".into()))
        .await
        .expect("set");
    let named = read(&db, row.id);
    assert_eq!(named.display_name.as_deref(), Some("Work account"));
    assert_eq!(named.shown_name(), "Work account");
    assert_eq!(named.name, "Anthropic", "the stored name stays");
    assert_eq!(named.id, row.id, "the id stays");

    set_display_name_in(&db, row.id, Some("   ".into()))
        .await
        .expect("clear");
    let cleared = read(&db, row.id);
    assert_eq!(cleared.display_name, None);
    assert_eq!(cleared.shown_name(), "Anthropic");
}

#[tokio::test]
async fn a_name_that_is_too_long_and_an_unknown_provider_are_refused() {
    let dir = tempfile::tempdir().expect("tmp dir");
    let row = provider();
    let db = vault(dir.path(), &row);

    let long = "x".repeat(DISPLAY_NAME_MAX_CHARS + 1);
    let refused = set_display_name_in(&db, row.id, Some(long)).await;
    assert!(matches!(refused, Err(HaexError::InvalidInput { .. })));
    assert_eq!(read(&db, row.id).display_name, None, "nothing was written");

    let unknown = set_enabled_in(&db, Uuid::new_v4(), false).await;
    assert!(
        matches!(unknown, Err(HaexError::InvalidInput { reason }) if reason.contains("not found"))
    );
}
