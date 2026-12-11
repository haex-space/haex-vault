//! Two devices that write one row of a re-keyed table offline reach the same row: its derived id
//! is the same on both, so they merge cell by cell and nothing is held (spec 118, US1 scenario 3,
//! SC-002, T019). Each table is written through the insert the app uses.

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use crate::chat::model_checks::store::{self as checks, Check, CheckRow, Status, Versions};
use crate::identity::VAULT_SCOPE_UUID;
use crate::storage::preferences::{self, PrefScope};
use crate::storage::query::{self, Query};
use crate::sync::test_support::{Device, Member};

/// `(id, value)` of every vault-wide row of `key`.
fn rows(device: &Device, key: &str) -> Vec<(String, String)> {
    let scope = VAULT_SCOPE_UUID.to_string();
    let key = key.to_string();
    query::read(device.db(), move |r| {
        r.query_map(
            "SELECT id, value FROM preferences WHERE vault_device_uuid = ?1 AND key = ?2",
            &[&scope, &key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })
    .expect("read preferences")
}

fn set(device: &Device, key: &str, value: &str) {
    device
        .db()
        .write(|tx| preferences::insert_or_update(tx, PrefScope::Vault, key, value))
        .expect("write the preference");
}

#[test]
fn a_vault_wide_preference_set_on_two_devices_offline_ends_as_one_row() {
    let main = Member::genesis();
    let other = Member::join(&main);
    set(&main.device, "ui.theme", "dark");
    // Written later, so its HLC is newer and its value wins on both devices.
    set(&other.device, "ui.theme", "light");

    other.device.pull_from(&main.device);
    main.device.pull_from(&other.device);

    for device in [&main.device, &other.device] {
        let rows = rows(device, "ui.theme");
        assert_eq!(rows.len(), 1, "one row: {rows:?}");
        assert_eq!(rows[0].1, "light");
        assert_eq!(
            rows[0].0,
            super::text_row_id("preferences", &[&VAULT_SCOPE_UUID.to_string(), "ui.theme"])
                .expect("row id")
        );
        assert!(
            device.db().held_groups().expect("held groups").is_empty(),
            "nothing is held"
        );
    }
}

/// Pulls both ways, so each device holds what the other wrote.
fn exchange(main: &Member, other: &Member) {
    other.device.pull_from(&main.device);
    main.device.pull_from(&other.device);
}

fn nothing_held(device: &Device) {
    assert!(
        device.db().held_groups().expect("held groups").is_empty(),
        "nothing is held"
    );
}

/// `(id, value)` of every row in `sql`, which selects two text columns.
fn pairs(device: &Device, sql: &'static str) -> Vec<(String, String)> {
    query::read(device.db(), move |r| {
        r.query_map(sql, &[], |row| Ok((row.get(0)?, row.get(1)?)))
    })
    .expect("read rows")
}

#[test]
fn an_extension_value_set_on_two_devices_offline_ends_as_one_row() {
    let main = Member::genesis();
    let other = Member::join(&main);
    let extension = Uuid::new_v4().to_string();
    main.device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO extensions (id, public_key, name, enabled, state, installed_at, \
                 updated_at) VALUES (?1, 'key', 'notes', 1, 'installed', 1, 1)",
                params![extension],
            )?;
            Ok(())
        })
        .expect("install the extension");
    exchange(&main, &other);
    // One device's row, which both write: a copy of its vault file writes it too.
    let device = main.device.db().device_id().to_string();
    for (member, value) in [(&main, "first"), (&other, "second")] {
        member
            .device
            .db()
            .write(|tx| {
                tx.execute(
                    crate::extensions::kv::SYNCED_INSERT,
                    params![device, extension, "draft", value],
                )?;
                Ok(())
            })
            .expect("set the value");
    }

    exchange(&main, &other);
    let expected = super::text_row_id("extension_kv", &[&device, &extension, "draft"]).expect("id");
    for member in [&main, &other] {
        let rows = pairs(&member.device, "SELECT id, value FROM extension_kv");
        assert_eq!(rows, [(expected.clone(), "second".to_string())]);
        nothing_held(&member.device);
    }
}

#[test]
fn a_model_check_written_on_two_devices_offline_ends_as_one_row() {
    let main = Member::genesis();
    let other = Member::join(&main);
    let device = main.device.db().device_id();
    let row = |status: Status, finished_at: i64| CheckRow {
        model_id: "model-a".to_string(),
        check: Check::ToolCall,
        status,
        failure_kind: None,
        matched_marker: None,
        duration_ms: 10,
        completion_tokens: None,
        file_sha256: "00".repeat(32),
        versions: Versions {
            suite: 1,
            support: 1,
        },
        finished_at,
    };
    for (member, status, at) in [(&main, Status::Failed, 1), (&other, Status::Passed, 2)] {
        member
            .device
            .db()
            .write(|tx| checks::write_row(tx, device, &row(status, at)))
            .expect("write the check");
    }

    exchange(&main, &other);
    let expected = super::text_row_id(
        "model_checks",
        &[&device.to_string(), "model-a", Check::ToolCall.as_str()],
    )
    .expect("id");
    for member in [&main, &other] {
        let rows = pairs(&member.device, "SELECT id, verdict FROM model_checks");
        assert_eq!(rows, [(expected.clone(), "passed".to_string())]);
        nothing_held(&member.device);
    }
}
