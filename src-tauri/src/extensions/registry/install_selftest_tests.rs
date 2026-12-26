//! The test extension of the self-test, embedded in the app, takes the normal way through the
//! preview and the install (spec 111 T050, FR-011): the person sees what it is and confirms its
//! permissions like for any other extension, and once installed it delivers its suites.

use std::sync::Arc;

use uuid::Uuid;

use super::{install_source, preview_source, BundleSource, ExtensionInstallArgs};
use crate::files::test_support::PathOpener;
use crate::marketplace::pending::PendingSlot;
use crate::passwords::test_support::open_test_vault;
use crate::selftest::extension_discovery::find;
use crate::selftest::run_ops::extension_suite_infos;
use crate::storage::known_devices;
use crate::vault_gate::{VaultDb, VaultGate};

fn vault() -> (tempfile::TempDir, VaultDb, Uuid) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()
        .first()
        .expect("the bootstrap registers this device")
        .vault_device_uuid;
    (dir, vault, device)
}

#[test]
fn the_page_names_the_embedded_bundle_as_a_source_of_its_own() {
    let source: BundleSource = serde_json::from_str(r#"{"kind":"selfTest"}"#).unwrap();
    assert_eq!(source, BundleSource::SelfTest);
}

#[tokio::test(start_paused = true)]
async fn the_preview_of_the_embedded_bundle_is_a_signed_extension_without_an_origin() {
    let (_dir, vault, _) = vault();

    let preview = preview_source(
        &vault,
        &PathOpener::default(),
        &PendingSlot::default(),
        &BundleSource::SelfTest,
    )
    .unwrap();

    assert!(preview.signature_valid, "{preview:?}");
    assert_eq!(preview.name.as_deref(), Some("selftest"));
    assert_eq!(preview.origin, None);
    assert!(preview.existing.is_none());
}

#[tokio::test(start_paused = true)]
async fn once_installed_its_suites_are_listed_with_the_suites_of_the_app() {
    let (_dir, vault, device) = vault();

    let installed = install_source(
        &vault,
        &PathOpener::default(),
        &PendingSlot::default(),
        ExtensionInstallArgs {
            source: BundleSource::SelfTest,
            accepted: vec![],
            confirmed: false,
            running: None,
            change_id: None,
        },
        device,
        1_000,
    )
    .unwrap();

    let found = vault.read_blocking(|q| Ok(find(q, device)?)).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, installed.ids.extension_id);
    let listed = extension_suite_infos(&found);
    assert!(!listed.is_empty());
    for suite in &listed {
        assert!(
            suite
                .id
                .starts_with(&format!("{}/", installed.ids.extension_id)),
            "{suite:?}"
        );
        assert_eq!(suite.extension.as_deref(), Some(found[0].title.as_str()));
        assert!(suite.name.is_some());
        assert!(suite.checks.is_empty());
    }
}
