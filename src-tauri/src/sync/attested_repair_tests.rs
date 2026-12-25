use std::collections::BTreeMap;

use haex_crdt::rusqlite::params;
use haex_crdt::{column_sig_preimage_from_parts, SignatureProvider, Verdict};
use serde_json::Value as JsonValue;

use super::*;
use crate::storage::query::{self, Query};
use crate::sync::column_signer::DeviceSigner;
use crate::sync::column_signer::FORMAT_V1;
use crate::sync::keys;
use crate::sync::removal::remove_device;
use crate::sync::signing::{self, Domain};
use crate::sync::test_support::{Device, Member};

fn write_thread(device: &Device, id: &str) {
    device
        .db()
        .write(|tx| {
            tx.execute(
                "INSERT INTO chat_threads (id, title, created_at, updated_at) VALUES (?1, ?1, 1, 1)",
                params![id],
            )?;
            Ok(())
        })
        .expect("write thread");
}

/// The signature and HLC of every column of the thread `id`, by column.
fn stored(device: &Device, id: &str) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let row: Option<(String, String)> = query::read(device.db(), |r| {
        r.query_row(
            "SELECT haex_column_sigs_no_sync, haex_column_hlcs_no_sync FROM chat_threads \
             WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    })
    .expect("read the columns");
    let (sigs, hlcs) = row.expect("the thread exists");
    let parse = |text: &str| serde_json::from_str(text).expect("a json object");
    (parse(&sigs), parse(&hlcs))
}

/// Makes the columns of the thread `id` look as the upgrade pass of the first 0.6 release left
/// them: written by another device, signed by this one with a claim of authorship.
// The raw connection is the point: a CRDT write would stamp new HLCs and signatures over the ones
// this test plants.
#[allow(clippy::disallowed_methods)]
fn plant_foreign_claims(member: &Member, author: &Member, id: &str) {
    let author = author.device.db().device_id();
    plant_claims_of(member, id, author);
}

/// A second device the list of `member` names: the author of the planted values.
fn listed_author(member: &Member) -> Member {
    let other = Member::join(member);
    member.add(&other);
    other
}

#[allow(clippy::disallowed_methods)]
fn plant_claims_of(member: &Member, id: &str, author: uuid::Uuid) {
    let node = format!("{:x}", u128::from_le_bytes(*author.as_bytes()));
    let row_key = format!(r#"{{"id":"{id}"}}"#);
    member
        .device
        .db()
        .with_connection(|conn| {
            let hlcs: String = conn.query_row(
                "SELECT haex_column_hlcs_no_sync FROM chat_threads WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )?;
            let hlcs: serde_json::Map<String, JsonValue> =
                serde_json::from_str(&hlcs).expect("column hlcs");
            let (mut new_hlcs, mut sigs) = (serde_json::Map::new(), serde_json::Map::new());
            for (column, hlc) in &hlcs {
                let hlc = hlc.as_str().expect("an hlc");
                let hlc = format!("{}/{node}", hlc.split_once('/').expect("an hlc").0);
                let value: String = conn.query_row(
                    &format!("SELECT json_quote(\"{column}\") FROM chat_threads WHERE id = ?1"),
                    params![id],
                    |r| r.get(0),
                )?;
                let value: JsonValue = serde_json::from_str(&value).expect("a json value");
                let preimage =
                    column_sig_preimage_from_parts("chat_threads", &row_key, column, &hlc, &value);
                let signature =
                    signing::sign(Domain::Column, &preimage, &member.keys.device_secret)
                        .expect("sign as the own device");
                let mut claim = vec![FORMAT_V1];
                claim.extend_from_slice(&member.keys.device_pubkey);
                claim.extend_from_slice(&signature);
                sigs.insert(column.clone(), JsonValue::String(keys::hex(&claim)));
                new_hlcs.insert(column.clone(), JsonValue::String(hlc));
            }
            conn.execute(
                "UPDATE chat_threads SET haex_column_hlcs_no_sync = ?1, \
                 haex_column_sigs_no_sync = ?2 WHERE id = ?3",
                params![
                    JsonValue::Object(new_hlcs).to_string(),
                    JsonValue::Object(sigs).to_string(),
                    id
                ],
            )?;
            Ok(())
        })
        .expect("plant the claims");
}

/// Damages the cryptographic signature while keeping its format and signer key plausible.
#[allow(clippy::disallowed_methods)]
fn damage_claim(member: &Member, id: &str) {
    member
        .device
        .db()
        .with_connection(|conn| {
            let raw: String = conn.query_row(
                "SELECT haex_column_sigs_no_sync FROM chat_threads WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )?;
            let mut signatures: serde_json::Map<String, JsonValue> =
                serde_json::from_str(&raw).expect("signature map");
            let encoded = signatures
                .get("title")
                .and_then(JsonValue::as_str)
                .expect("title signature");
            let mut bytes = crate::sync::presence::decode_hex(encoded).expect("hex signature");
            *bytes.last_mut().expect("signature bytes") ^= 1;
            signatures.insert("title".into(), JsonValue::String(keys::hex(&bytes)));
            conn.execute(
                "UPDATE chat_threads SET haex_column_sigs_no_sync = ?1 WHERE id = ?2",
                params![JsonValue::Object(signatures).to_string(), id],
            )?;
            Ok(())
        })
        .expect("damage the signature");
}

fn format_of(sig_hex: &str) -> u8 {
    u8::from_str_radix(&sig_hex[..2], 16).expect("a hex byte")
}

#[test]
fn claims_on_values_of_another_device_become_attestations_and_nothing_else_changes() {
    let member = Member::genesis_on(Device::with_device_signer());
    write_thread(&member.device, "own");
    write_thread(&member.device, "foreign");
    let author = listed_author(&member);
    plant_foreign_claims(&member, &author, "foreign");
    let (own_sigs, own_hlcs) = stored(&member.device, "own");
    let (planted, planted_hlcs) = stored(&member.device, "foreign");
    assert!(planted.values().all(|sig| format_of(sig) == FORMAT_V1));

    let outcome = run(member.device.db()).expect("repair");

    let (repaired, repaired_hlcs) = stored(&member.device, "foreign");
    assert_eq!(outcome, Outcome::Resigned(repaired.len()));
    assert!(!repaired.is_empty());
    assert!(
        repaired.values().all(|sig| format_of(sig) == 0x02),
        "every claim of authorship became an attestation: {repaired:?}"
    );
    assert_eq!(
        repaired_hlcs, planted_hlcs,
        "the HLCs, and so the order, stay"
    );
    assert_eq!(
        stored(&member.device, "own"),
        (own_sigs, own_hlcs),
        "a value this device wrote keeps its signature"
    );
}

#[test]
fn a_damaged_foreign_claim_is_not_repaired_as_an_attestation() {
    let member = Member::genesis_on(Device::with_device_signer());
    write_thread(&member.device, "foreign");
    let author = listed_author(&member);
    plant_foreign_claims(&member, &author, "foreign");
    damage_claim(&member, "foreign");
    let (before_signatures, before_hlcs) = stored(&member.device, "foreign");

    let outcome = run(member.device.db()).expect("repair");

    assert!(matches!(outcome, Outcome::Resigned(_)));
    let (after_signatures, after_hlcs) = stored(&member.device, "foreign");
    assert_eq!(
        after_signatures["title"], before_signatures["title"],
        "the damaged signature is left untouched"
    );
    assert_eq!(after_hlcs, before_hlcs, "the HLCs stay unchanged");
    let preimage = column_sig_preimage_from_parts(
        "chat_threads",
        r#"{"id":"foreign"}"#,
        "title",
        &before_hlcs["title"],
        &JsonValue::String("foreign".into()),
    );
    assert_eq!(
        DeviceSigner::of(member.device.db())
            .expect("registry lock")
            .expect("the device signer")
            .verify_column(
                &preimage,
                &JsonValue::String(after_signatures["title"].clone()),
            ),
        Verdict::Invalid,
        "normal signature verification is restored after the repair"
    );
}

#[test]
fn a_second_run_changes_nothing() {
    let member = Member::genesis_on(Device::with_device_signer());
    write_thread(&member.device, "foreign");
    let author = listed_author(&member);
    plant_foreign_claims(&member, &author, "foreign");
    run(member.device.db()).expect("first run");
    let after_first = stored(&member.device, "foreign");

    let outcome = run(member.device.db()).expect("second run");

    assert_eq!(outcome, Outcome::Resigned(0));
    assert_eq!(stored(&member.device, "foreign"), after_first);
}

#[test]
fn a_removed_local_device_does_not_vouch_for_other_devices_values() {
    let main = Member::genesis_on(Device::with_device_signer());
    let removed = Member::join(&main);
    main.add(&removed);
    removed.device.pull_from(&main.device);
    write_thread(&removed.device, "foreign");
    plant_foreign_claims(&removed, &main, "foreign");
    remove_device(
        &main.device.replica,
        &main.keys,
        &removed.keys.device_pubkey,
        5_000,
    )
    .expect("removed");
    removed.device.pull_from(&main.device);

    let before = stored(&removed.device, "foreign");
    let outcome = run(removed.device.db()).expect("run");

    assert!(
        matches!(outcome, Outcome::RemovedLocalSigner | Outcome::NoDeviceList),
        "a removed device must fail closed, got {outcome:?}"
    );
    assert_eq!(stored(&removed.device, "foreign"), before);
}

#[test]
fn a_vault_without_a_device_list_waits() {
    let device = Device::with_device_signer();

    assert_eq!(run(device.db()).expect("run"), Outcome::NoDeviceList);
}
