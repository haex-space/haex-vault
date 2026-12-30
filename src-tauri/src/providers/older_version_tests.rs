//! What a device with a version from before spec 128 writes on a vault with two accounts, and what
//! this version reads of it (data-model.md, "A device with an older version"). The writes are
//! replayed here: that version knows one row and one Abacus entry per vendor.

use std::sync::Arc;

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::connect::{write_delegate_provider, SignInTarget};
use super::delegate_credential::{self, Read, CALLER, KIND_DEVICE_CODE, VAULT_SCOPE};
use super::providers_tests::open_vault;
use crate::passwords::access::{Caller, Scope};
use crate::passwords::model::{ItemInput, KeyValueInput};
use crate::passwords::service::PasswordsService;
use crate::storage::providers::{self as storage, Provider};
use crate::vault_gate::{VaultDb, VaultGate};

const ABACUS: &str = "abacusai";

fn vault() -> (tempfile::TempDir, VaultDb) {
    let dir = tempfile::tempdir().expect("tmp dir");
    let db = VaultGate::new()
        .vault_db(Arc::clone(&open_vault(dir.path())))
        .expect("vault gate");
    (dir, db)
}

/// Two accounts of `vendor`, as this version signs them in; the first has the smaller id.
async fn two_accounts(db: &VaultDb, vendor: &str) -> [Uuid; 2] {
    let mut ids = Vec::new();
    for sign_in in ["first", "second"] {
        let target = SignInTarget::New {
            name: "Account".into(),
        };
        let marker = if vendor == ABACUS { "own" } else { sign_in };
        let row = write_delegate_provider(db, vendor, &target, marker.into())
            .await
            .expect("account");
        if vendor == ABACUS {
            delegate_credential::save(db, vendor, KIND_DEVICE_CODE, sign_in, row.id, false)
                .await
                .expect("entry");
        }
        ids.push(row.id);
    }
    ids.sort();
    [ids[0], ids[1]]
}

async fn rows(db: &VaultDb) -> Vec<Provider> {
    db.read(|r| storage::list_providers(r)).await.expect("rows")
}

async fn credential_of_row(db: &VaultDb, id: Uuid) -> Option<Vec<u8>> {
    rows(db)
        .await
        .into_iter()
        .find(|row| row.id == id)
        .expect("row")
        .credentials
}

async fn code_of(db: &VaultDb, id: Uuid) -> Option<String> {
    match delegate_credential::read(db, ABACUS, id)
        .await
        .expect("read")
    {
        Read::Ready(credential) => Some(credential.secret().to_owned()),
        Read::Missing => None,
    }
}

/// Removes the entries an older version takes for its own: all of them, or those in its scope.
async fn delete_entries(db: &VaultDb, only_vault_scope: bool) {
    let headers = db
        .read(|q| {
            crate::passwords::items::headers_in_scope(q, &Scope::All, &Caller::User)
                .map_err(Into::into)
        })
        .await
        .expect("headers");
    let passwords = PasswordsService::new(db.clone());
    for header in headers {
        let grants = [crate::passwords::access::Grant::new(
            crate::passwords::access::GrantAction::ReadWrite,
            Scope::All,
        )];
        let item = passwords
            .read_secret_item(&CALLER, &grants, header.id.clone())
            .await
            .expect("item");
        let in_vault_scope = item.key_values.iter().any(|pair| {
            pair.key.as_deref() == Some("device") && pair.value.as_deref() == Some(VAULT_SCOPE)
        });
        if !only_vault_scope || in_vault_scope {
            passwords
                .delete_owned_item(&CALLER, header.id)
                .await
                .expect("delete");
        }
    }
}

/// The older sign-in. Claude Code and Codex: the oldest row takes it, the others stay. Abacus: the
/// row with the smallest id survives, the others are deleted.
async fn older_sign_in(db: &VaultDb, vendor: &str, secret: &str) {
    let wanted = vendor.to_owned();
    let marker: Vec<u8> = if vendor == ABACUS {
        Vec::new()
    } else {
        secret.into()
    };
    db.write(move |tx| {
        let target = if wanted == ABACUS {
            let ids = storage::cli_delegate_provider_ids(tx, &wanted)?;
            for &other in &ids[1..] {
                storage::move_provider_references(tx, other, ids[0])?;
                storage::delete_provider(tx, other)?;
            }
            Some(ids[0])
        } else {
            // The older version's lookup: the vendor's row with the earliest creation time.
            storage::list_providers(tx)?
                .into_iter()
                .filter(|row| row.adapter.as_deref() == Some(wanted.as_str()))
                .min_by_key(|row| row.created_at)
                .map(|row| row.id)
        };
        tx.execute(
            "UPDATE providers SET credentials = ?1 WHERE id = ?2",
            params![marker, target.expect("a row").to_string()],
        )?;
        Ok(())
    })
    .await
    .expect("rows");
    if vendor == ABACUS {
        delete_entries(db, true).await;
        let pair = |key: &str, value: &str| KeyValueInput {
            key: key.to_owned(),
            value: Some(value.to_owned()),
        };
        let input = ItemInput {
            title: Some("Delegate: Abacus AI".to_owned()),
            password: Some(secret.to_owned()),
            tags: vec![delegate_credential::tag_of(ABACUS)],
            key_values: vec![pair("kind", KIND_DEVICE_CODE), pair("device", VAULT_SCOPE)],
            ..ItemInput::default()
        };
        PasswordsService::new(db.clone())
            .create_owned_item(&CALLER, input)
            .await
            .expect("entry");
    }
}

#[tokio::test]
async fn an_older_abacus_sign_in_is_read_by_the_kept_row() {
    let (_dir, db) = vault();
    let [first, _] = two_accounts(&db, ABACUS).await;

    older_sign_in(&db, ABACUS, "from-the-older-device").await;

    assert_eq!(rows(&db).await.len(), 1);
    assert_eq!(
        code_of(&db, first).await.as_deref(),
        Some("from-the-older-device")
    );
}

#[tokio::test]
async fn an_older_claude_or_codex_sign_in_overwrites_the_oldest_account_only() {
    for vendor in ["claude", "codex"] {
        let (_dir, db) = vault();
        let [smallest_id, oldest] = two_accounts(&db, vendor).await;
        // The oldest account is not the one with the smallest id.
        db.write(move |tx| {
            for (id, created_at) in [(smallest_id, 20_i64), (oldest, 10)] {
                tx.execute(
                    "UPDATE providers SET created_at = ?1 WHERE id = ?2",
                    params![created_at, id.to_string()],
                )?;
            }
            Ok(())
        })
        .await
        .expect("creation times");
        let untouched = credential_of_row(&db, smallest_id).await;

        older_sign_in(&db, vendor, "from-the-older-device").await;

        assert_eq!(rows(&db).await.len(), 2, "{vendor}");
        assert_eq!(
            credential_of_row(&db, oldest).await.as_deref(),
            Some(&b"from-the-older-device"[..]),
            "{vendor}"
        );
        assert_eq!(
            credential_of_row(&db, smallest_id).await,
            untouched,
            "{vendor}"
        );
    }
}

#[tokio::test]
async fn an_older_sign_out_signs_out_both_accounts() {
    for vendor in ["claude", "codex", ABACUS] {
        let (_dir, db) = vault();
        let ids = two_accounts(&db, vendor).await;

        db.write(move |tx| {
            for id in ids {
                storage::clear_credentials(tx, id)?;
            }
            Ok(())
        })
        .await
        .expect("sign out");
        delete_entries(&db, false).await;

        for id in ids {
            assert_eq!(credential_of_row(&db, id).await, None, "{vendor}");
            assert_eq!(code_of(&db, id).await, None, "{vendor}");
        }
    }
}

#[tokio::test]
async fn an_older_removal_leaves_the_other_account_its_own_sign_in() {
    for vendor in ["claude", "codex", ABACUS] {
        let (_dir, db) = vault();
        let [first, second] = two_accounts(&db, vendor).await;
        let own = credential_of_row(&db, second).await;
        let code = code_of(&db, second).await;

        // With another row of the vendor it deletes the row alone and keeps every entry.
        db.write(move |tx| {
            storage::delete_provider(tx, first)?;
            Ok(())
        })
        .await
        .expect("removed");

        assert_eq!(rows(&db).await.len(), 1, "{vendor}");
        assert_eq!(credential_of_row(&db, second).await, own, "{vendor}");
        assert_eq!(code_of(&db, second).await, code, "{vendor}");
    }
}
