use std::path::Path;
use std::sync::Arc;

use haex_crdt::rusqlite::params;

use super::*;
use crate::error::HaexError;
use crate::extensions::ids::backend_limits_id;
use crate::extensions::registry::install::install;
use crate::extensions::registry::remove::remove;
use crate::identity::VAULT_SCOPE_UUID;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::VaultGate;

const RAM: u64 = 8 * 1024 * 1024 * 1024;

fn installed() -> (tempfile::TempDir, VaultDb, Uuid, Uuid) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/extension_bundles/good-notes-like.xt"),
    )
    .unwrap();
    let ext = install(&vault, &bytes, vec![], false, device, 1)
        .unwrap()
        .ids
        .extension_id;
    (dir, vault, ext, device)
}

fn res(wall_clock_ms: Option<u64>, memory_mib: Option<u64>) -> BackendResources {
    BackendResources {
        wall_clock_ms,
        memory_mib,
        fuel: None,
    }
}

fn stored(vault: &VaultDb, ext: Uuid, device: Uuid) -> (BackendResources, BackendResources) {
    vault
        .read_blocking(move |q| {
            Ok((
                confirmed(q, ext).map_err(haex_crdt::Error::from)?,
                own(q, ext, device).map_err(haex_crdt::Error::from)?,
            ))
        })
        .unwrap()
}

fn confirm(vault: &VaultDb, ext: Uuid, request: BackendResources) {
    vault
        .write_blocking(move |tx| confirm_request(tx, ext, request))
        .unwrap();
}

fn rows(vault: &VaultDb) -> i64 {
    vault
        .read_blocking(|q| {
            Ok(
                q.query_row("SELECT COUNT(*) FROM extension_backend_limits", &[], |r| {
                    r.get::<_, i64>(0)
                })?
                .unwrap_or(0),
            )
        })
        .unwrap()
}

#[test]
fn the_confirmed_request_and_the_own_values_are_kept_apart() {
    let (_dir, vault, ext, device) = installed();
    assert_eq!(
        stored(&vault, ext, device),
        (res(None, None), res(None, None))
    );

    confirm(&vault, ext, res(Some(120_000), Some(8_000)));
    set(&vault, ext, device, res(Some(5_000), None), RAM).unwrap();
    assert_eq!(
        stored(&vault, ext, device),
        (res(Some(120_000), Some(8_000)), res(Some(5_000), None))
    );

    set(&vault, ext, device, res(None, Some(32)), RAM).unwrap();
    assert_eq!(stored(&vault, ext, device).1, res(Some(5_000), Some(32)));

    confirm(&vault, ext, res(None, None));
    assert_eq!(stored(&vault, ext, device).0, res(None, None));
    assert_eq!(rows(&vault), 1, "only this device's row is left");
}

#[test]
fn a_value_out_of_range_names_its_field_and_nothing_is_written() {
    let (_dir, vault, ext, device) = installed();
    for (values, field) in [
        (res(Some(999), None), "wallClockMs"),
        (res(Some(3_600_001), None), "wallClockMs"),
        (res(None, Some(15)), "memoryMib"),
        (res(Some(5_000), Some(1_025)), "memoryMib"),
    ] {
        match set(&vault, ext, device, values, RAM) {
            Err(HaexError::InvalidInput { reason }) => {
                assert_eq!(reason, format!("limit {field} out of bounds"));
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(rows(&vault), 0);
}

#[test]
fn a_reset_clears_one_value_or_both() {
    let (_dir, vault, ext, device) = installed();
    set(&vault, ext, device, res(Some(5_000), Some(32)), RAM).unwrap();
    reset(&vault, ext, device, Some(BackendLimitField::WallClockMs)).unwrap();
    assert_eq!(stored(&vault, ext, device).1, res(None, Some(32)));
    set(&vault, ext, device, res(Some(5_000), None), RAM).unwrap();
    reset(&vault, ext, device, None).unwrap();
    assert_eq!(stored(&vault, ext, device).1, res(None, None));
    assert_eq!(rows(&vault), 0);
}

#[test]
fn another_device_keeps_its_own_value() {
    let (_dir, vault, ext, device) = installed();
    set(&vault, ext, device, res(Some(5_000), None), RAM).unwrap();
    // The nil device stands in for a second one: it is the other row every vault has.
    let other = VAULT_SCOPE_UUID;
    confirm(&vault, ext, res(Some(7_000), None));
    assert_eq!(stored(&vault, ext, device).1, res(Some(5_000), None));
    assert_eq!(stored(&vault, ext, other).1, res(Some(7_000), None));
}

#[test]
fn a_row_of_a_missing_extension_is_refused_and_a_removed_extension_leaves_none() {
    let (_dir, vault, ext, device) = installed();
    let missing = Uuid::from_u128(1);
    assert!(matches!(
        set(&vault, missing, device, res(Some(5_000), None), RAM),
        Err(HaexError::ExtensionNotFound)
    ));
    let inserted = vault.write_blocking(move |tx| {
        tx.execute(
            "INSERT INTO extension_backend_limits (id, extension_id, vault_device_uuid) \
             VALUES (?1, ?2, ?3)",
            params![
                backend_limits_id(missing, device).to_string(),
                missing.to_string(),
                device.to_string()
            ],
        )?;
        Ok(())
    });
    assert!(inserted.is_err(), "the foreign key refuses the row");

    confirm(&vault, ext, res(Some(7_000), None));
    set(&vault, ext, device, res(Some(5_000), None), RAM).unwrap();
    remove(&vault, ext, false, 2).unwrap();
    assert_eq!(rows(&vault), 0);
}

mod of_a_backend {
    use serde_json::json;

    use super::*;
    use crate::extensions::backend::effective::{memory_ceiling, MIB};
    use crate::extensions::backend::test_support::{
        bundle, bundle_at, setup_bundle, setup_without_backend, BACKEND,
    };
    use crate::extensions::backend::{call, fixtures};

    const REQUESTING: &str = r#"{"component":"backend/backend.wasm","world":"haex:backend@0.1.0","resources":{"wallClockMs":120000,"memoryMiB":1048576}}"#;

    #[test]
    fn the_view_tells_request_own_and_effective_values_and_the_range() {
        let s = setup_bundle(&bundle(&fixtures::echo(), Some(REQUESTING), "{}"));
        set(
            &s.vault,
            s.extension,
            s.ctx.device,
            res(Some(5_000), None),
            RAM,
        )
        .unwrap();
        let view = view(&s.vault, s.extension, s.ctx.device, RAM).unwrap();
        let ceiling = memory_ceiling(RAM) / MIB;
        assert_eq!(
            view,
            BackendLimitsView {
                has_backend: true,
                request: res(Some(120_000), Some(1_048_576)).into(),
                own: res(Some(5_000), None).into(),
                effective: BackendValues {
                    wall_clock_ms: 5_000,
                    memory_mib: ceiling,
                },
                range: BackendRange {
                    wall_clock_ms: [1_000, 3_600_000],
                    memory_mib: [16, ceiling],
                },
                memory_ceiling_mib: ceiling,
                throttled: true,
            }
        );
    }

    #[test]
    fn an_extension_without_a_backend_has_an_empty_view_and_a_missing_one_none() {
        let s = setup_without_backend();
        assert_eq!(
            view(&s.vault, s.extension, s.ctx.device, RAM).unwrap(),
            BackendLimitsView::default()
        );
        assert!(matches!(
            view(&s.vault, Uuid::from_u128(1), s.ctx.device, RAM),
            Err(HaexError::ExtensionNotFound)
        ));
    }

    #[test]
    fn an_own_value_stays_through_an_update() {
        let s = setup_bundle(&bundle(&fixtures::echo(), Some(BACKEND), "{}"));
        set(
            &s.vault,
            s.extension,
            s.ctx.device,
            res(Some(5_000), None),
            RAM,
        )
        .unwrap();
        install(
            &s.vault,
            &bundle_at(&fixtures::counter(), "1.1.0"),
            vec![],
            false,
            s.ctx.device,
            2,
        )
        .unwrap();
        assert_eq!(
            stored(&s.vault, s.extension, s.ctx.device).1,
            res(Some(5_000), None)
        );
    }

    #[test]
    fn neither_a_page_nor_a_backend_can_change_a_limit() {
        let sql = r#"{"sql":"UPDATE extension_backend_limits SET wall_clock_ms = 3600000"}"#;
        let s = setup_bundle(&bundle(
            &fixtures::calls_host("extension_database_execute", sql),
            Some(REQUESTING),
            "{}",
        ));
        let _ = call(&s.ctx, &json!({"operation": "go"}));
        for method in [
            "extension_backend_limits_get",
            "extension_backend_limits_set",
            "extension_backend_limits_reset",
        ] {
            let refused = crate::extensions::bridge::dispatch::call(&s.ctx, method, &json!({}));
            assert_eq!(refused.unwrap_err().code.as_u16(), 8000, "{method}");
        }
        assert_eq!(
            stored(&s.vault, s.extension, s.ctx.device).0,
            res(Some(120_000), Some(1_048_576))
        );
    }
}
