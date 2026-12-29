//! The delegate credential entry (spec 096, T010; spec 128 research R2): save, read and delete per
//! account, duplicates of one account, entries from before accounts, and who may see them at all.

use std::sync::Arc;

use uuid::Uuid;

use super::*;
use crate::passwords::items;
use crate::passwords::model::ItemHeader;
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::VaultGate;

const SECRET: &str = "placeholder-device-code-of-delegate-credential-tests";
const VENDOR: &str = "abacusai";
const A: Uuid = Uuid::from_u128(1);
const B: Uuid = Uuid::from_u128(2);

fn vault() -> (tempfile::TempDir, VaultDb) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    (dir, vault)
}

/// The entries of the password manager the user sees (the user sees every owned entry).
async fn headers_of_user(db: &VaultDb) -> Vec<ItemHeader> {
    db.read(|q| items::headers_in_scope(q, &Scope::All, &Caller::User).map_err(Into::into))
        .await
        .expect("headers")
}

async fn secret_of(db: &VaultDb, account: Uuid) -> Option<String> {
    match read(db, VENDOR, account).await.expect("read") {
        Read::Ready(credential) => {
            assert_eq!(credential.kind(), KIND_DEVICE_CODE);
            Some(credential.secret().to_owned())
        }
        Read::Missing => None,
    }
}

async fn store(db: &VaultDb, secret: &str, account: Uuid) {
    save(db, VENDOR, KIND_DEVICE_CODE, secret, account, false)
        .await
        .expect("save");
}

/// The `device` values of every entry, sorted.
async fn scopes(db: &VaultDb) -> Vec<String> {
    let passwords = PasswordsService::new(db.clone());
    let mut found: Vec<String> = entries(&passwords, VENDOR)
        .await
        .expect("entries")
        .iter()
        .filter_map(|item| field(item, SCOPE_FIELD).map(str::to_owned))
        .collect();
    found.sort();
    found
}

/// An entry as an older version writes it (no `account`), or one of `account`.
async fn create(db: &VaultDb, secret: &str, account: Option<Uuid>) {
    let mut key_values = vec![
        KeyValueInput {
            key: "kind".to_owned(),
            value: Some(KIND_DEVICE_CODE.to_owned()),
        },
        KeyValueInput {
            key: "device".to_owned(),
            value: Some(VAULT_SCOPE.to_owned()),
        },
    ];
    if let Some(account) = account {
        key_values.push(KeyValueInput {
            key: "account".to_owned(),
            value: Some(account.to_string()),
        });
    }
    let input = ItemInput {
        title: Some("Delegate: Abacus AI".to_owned()),
        password: Some(secret.to_owned()),
        tags: vec![tag_of(VENDOR)],
        key_values,
        ..ItemInput::default()
    };
    PasswordsService::new(db.clone())
        .create_owned_item(&CALLER, input)
        .await
        .expect("create");
}

/// A connected row of the vendor with the given marker.
fn row(db: &VaultDb, id: Uuid, marker: &[u8]) {
    let row = providers::Provider {
        id,
        kind: ProviderKind::CliDelegate,
        adapter: Some(VENDOR.to_owned()),
        name: VENDOR.to_owned(),
        base_url: None,
        credentials: Some(marker.to_vec()),
        created_at: 0,
        capability: providers::ProviderCapability::Chat,
        enabled: true,
        display_name: None,
    };
    futures::executor::block_on(db.write(move |tx| {
        providers::insert_provider(tx, &row)?;
        Ok(())
    }))
    .expect("row");
}

#[tokio::test]
async fn a_saved_credential_reads_back_for_its_account_only() {
    let (_dir, db) = vault();
    assert_eq!(secret_of(&db, A).await, None);

    store(&db, SECRET, A).await;

    assert_eq!(secret_of(&db, A).await.as_deref(), Some(SECRET));
    assert_eq!(secret_of(&db, B).await, None);
}

#[tokio::test]
async fn the_entry_is_titled_tagged_and_owned_by_the_delegate_feature() {
    let (_dir, db) = vault();
    store(&db, SECRET, A).await;

    let headers = headers_of_user(&db).await;
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].title.as_deref(), Some("Delegate: Abacus AI"));
    assert_eq!(headers[0].owner.as_deref(), Some(FEATURE));
    assert!(headers[0]
        .tags
        .iter()
        .any(|tag| tag.name == "haex-delegate-abacusai"));
    assert_eq!(tag_of(VENDOR), "haex-delegate-abacusai");
}

#[tokio::test]
async fn saving_again_keeps_one_entry_with_the_new_secret() {
    let (_dir, db) = vault();
    store(&db, "first-code", A).await;
    store(&db, SECRET, A).await;

    assert_eq!(headers_of_user(&db).await.len(), 1);
    assert_eq!(secret_of(&db, A).await.as_deref(), Some(SECRET));
}

#[tokio::test]
async fn duplicates_of_one_account_resolve_to_the_newest_and_the_next_save_removes_them() {
    let (_dir, db) = vault();
    // Two entries of the same account, as two devices saving at once leave them after a sync.
    for secret in ["older-code", "newer-code"] {
        create(&db, secret, Some(A)).await;
        // The entries must differ in `updated_at`, which has a resolution of a second.
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    }
    assert_eq!(headers_of_user(&db).await.len(), 2);
    assert_eq!(secret_of(&db, A).await.as_deref(), Some("newer-code"));

    store(&db, SECRET, A).await;

    assert_eq!(headers_of_user(&db).await.len(), 1);
    assert_eq!(secret_of(&db, A).await.as_deref(), Some(SECRET));
}

#[tokio::test]
async fn a_second_account_keeps_the_first_and_stays_out_of_the_vault_scope() {
    let (_dir, db) = vault();
    store(&db, "code-of-a", A).await;
    store(&db, "code-of-b", B).await;
    store(&db, "new-code-of-b", B).await;

    assert_eq!(secret_of(&db, A).await.as_deref(), Some("code-of-a"));
    assert_eq!(secret_of(&db, B).await.as_deref(), Some("new-code-of-b"));
    // What an older version reads and replaces is the first account's entry alone.
    assert_eq!(scopes(&db).await, [B.to_string(), VAULT_SCOPE.to_owned()]);
}

#[tokio::test]
async fn an_entry_from_before_serves_the_only_row_with_an_empty_marker() {
    let (_dir, db) = vault();
    row(&db, A, b"");
    row(&db, B, OWN_MARKER);
    create(&db, "old-code", None).await;

    assert!(may_use_legacy(&db, VENDOR, A).await.unwrap());
    assert_eq!(secret_of(&db, A).await.as_deref(), Some("old-code"));
    assert_eq!(secret_of(&db, B).await, None);
}

#[tokio::test]
async fn an_entry_from_before_serves_nobody_when_two_rows_could_own_it() {
    let (_dir, db) = vault();
    row(&db, B, b"");
    row(&db, A, b"");
    create(&db, "old-code", None).await;

    for account in [A, B] {
        assert!(!may_use_legacy(&db, VENDOR, account).await.unwrap());
        assert_eq!(secret_of(&db, account).await, None);
    }
}

#[tokio::test]
async fn an_account_signed_in_since_does_not_borrow_an_entry_from_before() {
    let (_dir, db) = vault();
    row(&db, A, OWN_MARKER);
    create(&db, "old-code", None).await;

    assert_eq!(
        secret_of(&db, A).await,
        None,
        "its own entry has not synced"
    );
}

#[tokio::test]
async fn a_newer_entry_of_an_older_version_wins_for_its_row_only() {
    let (_dir, db) = vault();
    row(&db, A, b"");
    row(&db, B, OWN_MARKER);
    create(&db, "code-of-a", Some(A)).await;
    create(&db, "code-of-b", Some(B)).await;
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    create(&db, "from-the-older-device", None).await;

    assert_eq!(
        secret_of(&db, A).await.as_deref(),
        Some("from-the-older-device")
    );
    assert_eq!(secret_of(&db, B).await.as_deref(), Some("code-of-b"));
}

#[tokio::test]
async fn after_a_sign_in_on_an_older_device_the_kept_row_uses_that_sign_in() {
    let (_dir, db) = vault();
    // What an older version leaves of two accounts: the row with the smallest id alone, with an
    // empty marker, its own entry in the vault scope replaced by one that names no account.
    row(&db, A, b"");
    create(&db, "code-from-the-older-device", None).await;
    save(&db, VENDOR, KIND_DEVICE_CODE, "code-of-b", B, false)
        .await
        .expect("the entry of the removed row stays behind");

    assert_eq!(
        secret_of(&db, A).await.as_deref(),
        Some("code-from-the-older-device")
    );
}

#[tokio::test]
async fn the_first_new_sign_in_replaces_the_entry_from_before() {
    let (_dir, db) = vault();
    row(&db, A, b"");
    create(&db, "old-code", None).await;

    save(&db, VENDOR, KIND_DEVICE_CODE, SECRET, A, true)
        .await
        .expect("save");

    assert_eq!(headers_of_user(&db).await.len(), 1);
    assert_eq!(secret_of(&db, A).await.as_deref(), Some(SECRET));
    assert_eq!(scopes(&db).await, [VAULT_SCOPE]);
}

#[tokio::test]
async fn deleting_one_account_leaves_the_others_and_deleting_the_vendor_takes_all() {
    let (_dir, db) = vault();
    delete(&db, VENDOR).await.expect("nothing to delete");
    store(&db, "code-of-a", A).await;
    store(&db, "code-of-b", B).await;

    delete_account(&db, VENDOR, B, false).await.expect("b");
    delete_account(&db, VENDOR, B, false)
        .await
        .expect("nothing to delete");
    assert_eq!(secret_of(&db, B).await, None);
    assert_eq!(secret_of(&db, A).await.as_deref(), Some("code-of-a"));

    delete(&db, VENDOR).await.expect("delete");
    assert!(headers_of_user(&db).await.is_empty());
}

#[tokio::test]
async fn the_entry_of_one_vendor_is_not_the_entry_of_another() {
    let (_dir, db) = vault();
    store(&db, SECRET, A).await;
    save(&db, "claude", "oauth_token", "other-secret", B, false)
        .await
        .unwrap();

    delete(&db, VENDOR).await.unwrap();

    assert_eq!(secret_of(&db, A).await, None);
    let headers = headers_of_user(&db).await;
    assert_eq!(headers.len(), 1);
    assert!(headers[0]
        .tags
        .iter()
        .any(|tag| tag.name == "haex-delegate-claude"));
}

#[tokio::test]
async fn the_entry_is_invisible_to_the_built_in_agent_and_visible_to_the_user() {
    let (_dir, db) = vault();
    store(&db, SECRET, A).await;
    let passwords = PasswordsService::new(db.clone());

    let agent = passwords
        .list_headers(&Caller::BuiltinAgent, &[])
        .await
        .expect("the agent's list");
    match agent {
        Headers::Agent(rows) => assert!(rows.is_empty(), "the agent sees {} entries", rows.len()),
        Headers::Items(rows) => assert!(rows.is_empty(), "the agent sees {} entries", rows.len()),
    }
    assert_eq!(headers_of_user(&db).await.len(), 1);
}

#[tokio::test]
async fn an_empty_secret_or_kind_is_refused_and_nothing_is_written() {
    let (_dir, db) = vault();
    for (kind, secret) in [("", SECRET), (KIND_DEVICE_CODE, "")] {
        let result = save(&db, VENDOR, kind, secret, A, false).await;
        assert!(
            matches!(result, Err(HaexError::InvalidInput { .. })),
            "{kind:?}"
        );
    }
    assert!(headers_of_user(&db).await.is_empty());
}

#[tokio::test]
async fn an_entry_without_a_secret_or_kind_reads_as_missing() {
    let (_dir, db) = vault();
    let passwords = PasswordsService::new(db.clone());
    let input = ItemInput {
        title: Some("Delegate: Abacus AI".to_owned()),
        tags: vec![tag_of(VENDOR)],
        key_values: vec![KeyValueInput {
            key: "account".to_owned(),
            value: Some(A.to_string()),
        }],
        ..ItemInput::default()
    };
    passwords.create_owned_item(&CALLER, input).await.unwrap();

    assert_eq!(secret_of(&db, A).await, None);
}

#[test]
fn a_credential_prints_no_secret() {
    let credential = Credential {
        kind: KIND_DEVICE_CODE.to_owned(),
        secret: Zeroizing::new(SECRET.to_owned()),
    };
    let alone = format!("{credential:?}");
    let wrapped = format!("{:?}", Read::Ready(credential));
    assert!(!alone.contains(SECRET), "{alone}");
    assert!(!wrapped.contains(SECRET), "{wrapped}");
}
