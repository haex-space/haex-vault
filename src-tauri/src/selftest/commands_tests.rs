//! Tests of the status the developer page reads (spec 111 T011).

use std::sync::Arc;

use uuid::Uuid;

use super::commands::{declare_in, status_of, undeclare_in, SelfTestEligibility, SelfTestRefusal};
use crate::extensions::dev;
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
