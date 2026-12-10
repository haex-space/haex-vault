use std::sync::Arc;

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::*;
use crate::storage::query::Query;
use crate::sync::change::PAGE_BUDGET;
use crate::sync::device_list::{self, DeviceList, RemovedDevice};
use crate::sync::keys;
use crate::sync::outbound::serve_pull_with_budget;
use crate::sync::test_support::{open_vault, open_vault_with_limit, pull_into, Device};

#[path = "inbound_aborts_and_removals_tests.rs"]
mod aborts_and_removals;
#[path = "inbound_pulling_tests.rs"]
mod pulling;
#[path = "inbound_steps_and_closing_tests.rs"]
mod steps_and_closing;

fn write_thread(device: &Device, id: &str, title: &str) {
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO chat_threads (id, title, created_at, updated_at) VALUES (?1, ?2, 1, 1) \
                 ON CONFLICT(id) DO UPDATE SET title = excluded.title",
                params![id, title],
            )?;
            Ok(())
        })
        .expect("write thread");
}

fn delete_thread(device: &Device, id: &str) {
    device
        .db()
        .write(|tx| {
            tx.execute("DELETE FROM chat_threads WHERE id = ?1", params![id])?;
            Ok(())
        })
        .expect("delete thread");
}

fn title(device: &Device, id: &str) -> Option<String> {
    query::read(device.db(), |r| {
        r.query_row(
            "SELECT title FROM chat_threads WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
    })
    .expect("read title")
}

fn progress_of(device: &Device, origin: &Device) -> Option<String> {
    device
        .replica
        .progress()
        .expect("progress")
        .get(&origin.db().device_id())
        .cloned()
}

pub(super) fn page_with(change: Change) -> Page {
    Page {
        changes: vec![change],
        group_continues: false,
        more: false,
        served: Vector::new(),
    }
}

pub(super) fn foreign_change(table: &str) -> (Uuid, Change) {
    let origin = Uuid::new_v4();
    let node = u128::from_le_bytes(*origin.as_bytes());
    let now = uhlc_now();
    (
        origin,
        crate::sync::test_support::signed(Change {
            table: table.to_string(),
            row_pks: r#"{"id":"x"}"#.to_string(),
            column: "title".to_string(),
            hlc: format!("{now}/{node:x}"),
            value: r#""v""#.to_string(),
            continues: false,
            sig: String::new(),
            delivered_at: None,
        }),
    )
}

/// An NTP64 timestamp for now, as haex-crdt's HLCs carry it.
fn uhlc_now() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time");
    haex_crdt::uhlc::NTP64::from(now).as_u64()
}

/// Gives `device` a vault identity and a second device list that removes
/// `origin` with `limit`.
fn remove_on(device: &Device, origin: Uuid, limit: &str) {
    crate::sync::genesis::ensure_sync_state(device.db(), Uuid::new_v4(), true).expect("genesis");
    device
        .db()
        .write(|tx| {
            let vault = keys::vault_pubkey(tx)?.expect("identity");
            let secret = keys::vault_secret(tx)?.expect("secret");
            let first = device_list::valid_lists(&device_list::load_all(tx)?, &vault)
                .into_values()
                .next()
                .expect("first list");
            let list = DeviceList {
                generation: 2,
                removed: vec![RemovedDevice {
                    device_pubkey: [7; 32],
                    vault_device_uuid: origin,
                    limit_hlc: limit.to_string(),
                    removed_at: 1,
                }],
                base_list_hash: Some(first.hash),
                ..first.list
            };
            let signed =
                device_list::sign_list(list, &secret).map_err(haex_crdt::Error::consumer)?;
            device_list::insert(tx, &signed)
        })
        .expect("second list");
}

/// Gives `device` a vault identity and two lists of the second generation:
/// the effective one removes another device, the one that lost the
/// tie-break removes `origin` with `limit`.
fn fork_on(device: &Device, origin: Uuid, limit: &str) {
    crate::sync::genesis::ensure_sync_state(device.db(), Uuid::new_v4(), true).expect("genesis");
    device
        .db()
        .write(|tx| {
            let vault = keys::vault_pubkey(tx)?.expect("identity");
            let secret = keys::vault_secret(tx)?.expect("secret");
            let first = device_list::valid_lists(&device_list::load_all(tx)?, &vault)
                .into_values()
                .next()
                .expect("first list");
            let removing = |device_pubkey, vault_device_uuid, limit_hlc: &str, issued_at| {
                let list = DeviceList {
                    generation: 2,
                    removed: vec![RemovedDevice {
                        device_pubkey,
                        vault_device_uuid,
                        limit_hlc: limit_hlc.to_string(),
                        removed_at: 1,
                    }],
                    issued_at,
                    base_list_hash: Some(first.hash),
                    ..first.list.clone()
                };
                device_list::sign_list(list, &secret).map_err(haex_crdt::Error::consumer)
            };
            let winner = removing([7; 32], Uuid::new_v4(), limit, 1)?;
            let loser = (2..)
                .map(|issued_at| removing([8; 32], origin, limit, issued_at))
                .find(|signed| signed.as_ref().map_or(true, |s| s.hash > winner.hash))
                .expect("a losing list")?;
            device_list::insert(tx, &winner)?;
            device_list::insert(tx, &loser)
        })
        .expect("forked lists");
}
