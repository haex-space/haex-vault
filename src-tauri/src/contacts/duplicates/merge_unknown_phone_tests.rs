//! A target on a phone this device does not know must not stop a merge: the target another device
//! synced names a `vault_device_uuid` without a `known_devices` row here, and carrying it over
//! would fail on the foreign key.

use haex_crdt::rusqlite::params;

use super::tests::{create, group, load, merge};
use crate::contacts::service::test_support::{account, add_phone, test_vault, TestVault};
use crate::contacts::targets;
use crate::storage::query::Query;

/// Gives `contact` a target on a phone this device has no `known_devices` row for, the way a target
/// synced from another device arrives (the sync does not check the foreign key).
fn add_target_on_unknown_phone(vault: &TestVault, contact: &str) {
    let (contact, stranger) = (contact.to_owned(), uuid::Uuid::new_v4().to_string());
    // The foreign key cannot be switched off inside a CRDT transaction, so this one statement runs
    // on the connection itself.
    #[allow(clippy::disallowed_methods)]
    vault
        .db
        .with_connection(move |conn| {
            conn.execute_batch("PRAGMA foreign_keys = OFF")?;
            conn.execute(
                "INSERT INTO haex_contacts_targets \
                 (id, contact_id, vault_device_uuid, account_type, account_name) \
                 VALUES (?1, ?2, ?3, 'com.google', 'a@example.org')",
                params![uuid::Uuid::new_v4().to_string(), contact, stranger],
            )?;
            conn.execute_batch("PRAGMA foreign_keys = ON")?;
            Ok(())
        })
        .expect("target on an unknown phone");
}

fn target_rows(vault: &TestVault, contact: &str) -> usize {
    let contact = contact.to_owned();
    vault
        .db
        .read_blocking(move |q| {
            Ok(q.query_map(
                "SELECT id FROM haex_contacts_targets WHERE contact_id = ?1",
                params![contact],
                |row| row.get::<_, String>(0),
            )?
            .len())
        })
        .expect("count targets")
}

#[tokio::test]
async fn a_target_on_an_unknown_phone_does_not_stop_the_merge() {
    let vault = test_vault();
    let winner = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    let loser = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    add_target_on_unknown_phone(&vault, &loser.id);

    merge(&vault, group(&winner, &[&loser])).await;

    assert_eq!(target_rows(&vault, &winner.id), 0, "nothing to carry over");
    assert_eq!(
        target_rows(&vault, &loser.id),
        0,
        "the loser keeps no target"
    );
    assert!(
        load(&vault, &winner.id).is_ok(),
        "the winner is still there and loads"
    );
}

#[tokio::test]
async fn known_phones_still_move_when_another_target_is_on_an_unknown_phone() {
    let vault = test_vault();
    let pixel = add_phone(
        &vault,
        "Pixel",
        true,
        vec![account("com.google", "a@example.org")],
    );
    let winner = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    let loser = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    add_target_on_unknown_phone(&vault, &loser.id);
    let (contact, device) = (loser.id.clone(), pixel.clone());
    vault
        .db
        .write_blocking(move |tx| {
            targets::set(tx, &contact, &device, ("com.google", "a@example.org")).map_err(Into::into)
        })
        .expect("target");

    merge(&vault, group(&winner, &[&loser])).await;

    let merged = load(&vault, &winner.id).expect("the winner stays");
    let devices: Vec<&str> = merged.targets.iter().map(|t| t.device.as_str()).collect();
    assert_eq!(devices, vec![pixel.as_str()], "only the known phone moved");
    assert_eq!(target_rows(&vault, &loser.id), 0);
}

#[tokio::test]
async fn a_target_on_an_unknown_phone_is_no_obstacle_for_the_winner_either() {
    let vault = test_vault();
    let winner = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    let loser = create(&vault, "Anna", "Schmidt", vec![("phone", "0170 1234567")]).await;
    add_target_on_unknown_phone(&vault, &winner.id);

    merge(&vault, group(&winner, &[&loser])).await;

    assert_eq!(
        target_rows(&vault, &winner.id),
        1,
        "the winner keeps its own target"
    );
}
