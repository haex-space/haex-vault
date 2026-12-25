//! Tests of the status the developer page reads (spec 111 T011).

use std::sync::Arc;

use uuid::Uuid;

use super::bundle::BUNDLE;
use super::commands::{declare_in, status_of, undeclare_in, SelfTestEligibility, SelfTestRefusal};
use super::run_ops::ext_suite_id;
use crate::extensions::dev;
use crate::extensions::registry::install::install;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::{VaultDb, VaultGate};

fn vault() -> (tempfile::TempDir, VaultDb, Uuid) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    (dir, vault, device)
}

fn developer_mode(vault: &VaultDb, device: Uuid, on: bool) {
    vault
        .write_blocking(move |tx| dev::set_mode(tx, device, on).map_err(Into::into))
        .expect("developer mode");
}

#[tokio::test]
async fn the_status_follows_developer_mode_and_the_declaration() {
    let (_dir, vault, device) = vault();

    let status = status_of(&vault, device, None, false, true)
        .await
        .expect("status");
    assert!(!status.developer_mode);
    assert_eq!(
        status.eligibility,
        SelfTestEligibility::Refused {
            reason: SelfTestRefusal::DeveloperModeOff
        }
    );

    developer_mode(&vault, device, true);
    let status = status_of(&vault, device, None, false, true)
        .await
        .expect("status");
    assert_eq!(
        status.eligibility,
        SelfTestEligibility::Refused {
            reason: SelfTestRefusal::NotATestVault
        }
    );

    declare_in(&vault, device, 42, false)
        .await
        .expect("declare");
    let status = status_of(&vault, device, Some("run-1".to_owned()), false, true)
        .await
        .expect("status");
    assert_eq!(status.eligibility, SelfTestEligibility::Declared);
    assert_eq!(status.declared_at_ms, Some(42));
    assert_eq!(status.active_run.as_deref(), Some("run-1"));
    // A vault of the user's own is never the published one: the page offers the declaration.
    assert!(!status.published);

    undeclare_in(&vault, device, false)
        .await
        .expect("undeclare");
    let status = status_of(&vault, device, None, false, true)
        .await
        .expect("status");
    assert_eq!(status.declared_at_ms, None);
}

#[tokio::test]
async fn the_status_uses_the_classification_fixed_for_the_session() {
    let (_dir, vault, device) = vault();
    developer_mode(&vault, device, true);

    let status = status_of(&vault, device, None, true, true)
        .await
        .expect("status");
    assert!(status.published);
    assert_eq!(status.eligibility, SelfTestEligibility::Published);
}

#[tokio::test]
async fn a_vault_without_a_test_extension_lists_none() {
    let (_dir, vault, device) = vault();
    let status = status_of(&vault, device, None, false, true)
        .await
        .expect("status");
    assert_eq!(status.test_extensions, Some(vec![]));
}

#[tokio::test]
async fn the_installed_test_extension_is_listed_with_the_ids_a_start_takes() {
    let (_dir, vault, device) = vault();
    let id = install(&vault, BUNDLE, vec![], false, device, 1)
        .expect("install the embedded bundle")
        .ids
        .extension_id;

    let status = status_of(&vault, device, None, false, true)
        .await
        .expect("status");

    let extensions = status.test_extensions.expect("read");
    assert_eq!(extensions.len(), 1);
    let listed = &extensions[0];
    assert_eq!(listed.id, id.to_string());
    assert_eq!(listed.title, "Self-test");
    assert_eq!(listed.suites.len(), 1);
    assert_eq!(listed.suites[0].id, ext_suite_id(id, "files"));
    assert_eq!(listed.suites[0].name, "File streams");
}

#[tokio::test]
#[allow(clippy::disallowed_methods)]
async fn an_inventory_that_cannot_be_read_is_unknown_and_hides_no_state() {
    let (_dir, db) = open_test_vault();
    let db = Arc::new(db);
    let vault = VaultGate::new().vault_db(db.clone()).unwrap();
    db.with_connection(|conn| Ok(conn.execute_batch("DROP TABLE extension_device_status")?))
        .expect("break the inventory");

    let status = status_of(&vault, Uuid::new_v4(), None, true, true)
        .await
        .expect("the status is still read");

    assert!(status.published);
    assert_eq!(status.test_extensions, None);
}
