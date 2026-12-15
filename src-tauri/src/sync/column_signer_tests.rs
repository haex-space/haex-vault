use serde_json::json;
use uuid::Uuid;

use super::*;
use crate::storage::query;
use crate::sync::device_list::{sign_list, DeviceList, ListedDevice, RemovedDevice, Role};
use crate::sync::keys::random_secret_key;
use crate::sync::signing::xonly_public_key;
use crate::sync::test_support::open_vault;

fn hlc_for(signer: &DeviceSigner, time: u64) -> String {
    let node = u128::from_le_bytes(*signer.device_uuid().expect("registered device").as_bytes());
    format!("{time}/{node:x}")
}

pub(super) fn preimage(hlc: &str) -> Vec<u8> {
    haex_crdt::column_sig_preimage_from_parts(
        "chat_threads",
        r#"{"id":"t1"}"#,
        "title",
        hlc,
        &json!("hello"),
    )
}

/// A signer with `keys`, loaded from a vault without device lists.
pub(super) fn signer_with(keys: &DeviceKeys) -> DeviceSigner {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_vault(dir.path());
    let signer = DeviceSigner::new();
    query::read(&db, |r| signer.load(r, keys)).expect("load");
    signer.register(db.device_id());
    signer
}

fn sign(signer: &DeviceSigner, hlc: &str) -> JsonValue {
    let bytes = signer.sign_column(&preimage(hlc)).expect("sign");
    JsonValue::String(keys::hex(&bytes))
}

pub(super) struct Vault {
    pub(super) secret: Zeroizing<[u8; 32]>,
    pub(super) pubkey: [u8; 32],
}

pub(super) fn vault() -> Vault {
    let secret = random_secret_key();
    let pubkey = xonly_public_key(&secret).expect("public key");
    Vault { secret, pubkey }
}

fn listed(pubkey: [u8; 32], tag: u8) -> ListedDevice {
    ListedDevice {
        device_pubkey: pubkey,
        endpoint_id: [tag; 32],
        role: Role::Main,
        vault_device_uuid: Uuid::from_bytes([tag; 16]),
        name_sealed: vec![tag],
        added_at: 1,
    }
}

fn listed_as(pubkey: [u8; 32], vault_device_uuid: Uuid, tag: u8) -> ListedDevice {
    ListedDevice {
        device_pubkey: pubkey,
        endpoint_id: [tag; 32],
        role: Role::Main,
        vault_device_uuid,
        name_sealed: vec![tag],
        added_at: 1,
    }
}

/// A first list of `vault` that names `devices` and removes `removed` up to its limit.
fn stored_list(
    vault: &Vault,
    devices: &[[u8; 32]],
    removed: Option<([u8; 32], &str)>,
) -> StoredList {
    stored_list_with_uuids(vault, devices, &[], removed)
}

pub(super) fn stored_list_with_uuids(
    vault: &Vault,
    devices: &[[u8; 32]],
    device_uuids: &[Uuid],
    removed: Option<([u8; 32], &str)>,
) -> StoredList {
    let removed_uuid = removed
        .and_then(|(key, _)| {
            devices
                .iter()
                .position(|device| *device == key)
                .and_then(|index| device_uuids.get(index).copied())
        })
        .unwrap_or_else(|| Uuid::from_bytes([0xee; 16]));
    let listed_devices: Vec<_> = devices
        .iter()
        .enumerate()
        .filter(|(_, key)| removed.is_none_or(|(removed_key, _)| **key != removed_key))
        .collect();
    let list = DeviceList {
        vault: vault.pubkey,
        generation: 1,
        devices: listed_devices
            .into_iter()
            .zip(1u8..)
            .map(|((index, key), tag)| {
                let uuid = device_uuids
                    .get(index)
                    .copied()
                    .unwrap_or_else(|| Uuid::from_bytes([tag; 16]));
                listed_as(*key, uuid, tag)
            })
            .collect(),
        removed: removed
            .map(|(key, limit_hlc)| RemovedDevice {
                device_pubkey: key,
                vault_device_uuid: removed_uuid,
                limit_hlc: limit_hlc.to_string(),
                removed_at: 2,
            })
            .into_iter()
            .collect(),
        issued_by: [0; 32],
        issued_at: 1,
        base_list_hash: None,
    };
    let signed = sign_list(list, &vault.secret).expect("sign list");
    StoredList {
        hash: signed.hash.to_vec(),
        generation: 1,
        payload: signed.payload,
        signature: signed.signature.to_vec(),
    }
}

#[test]
fn a_signature_is_the_format_byte_the_key_and_a_bip340_signature() {
    let keys = DeviceKeys::generate();
    let signer = signer_with(&keys);
    let hlc = hlc_for(&signer, 100);
    let bytes = signer.sign_column(&preimage(&hlc)).expect("sign");
    assert_eq!(bytes.len(), SIGNATURE_LEN);
    assert_eq!(bytes[0], FORMAT_V1);
    assert_eq!(&bytes[1..33], &keys.device_pubkey);
    let (pubkey, signature) = parse_signature(&keys::hex(&bytes)).expect("parse");
    signing::verify(Domain::Column, &preimage(&hlc), &signature, &pubkey).expect("verifies");
    assert_eq!(signer.author_id().0, keys::hex(&keys.device_pubkey));
}

#[test]
fn the_own_key_is_trusted_without_a_device_list() {
    let signer = signer_with(&DeviceKeys::generate());
    let hlc = hlc_for(&signer, 100);
    let sig = sign(&signer, &hlc);
    assert_eq!(signer.verify_column(&preimage(&hlc), &sig), Verdict::Valid);
}

#[test]
fn a_key_no_list_names_is_unknown_until_a_list_names_it() {
    let other = DeviceKeys::generate();
    let writer = signer_with(&other);
    let reader = signer_with(&DeviceKeys::generate());
    let hlc = hlc_for(&writer, 100);
    let sig = sign(&writer, &hlc);
    assert_eq!(
        reader.verify_column(&preimage(&hlc), &sig),
        Verdict::UnknownSigner
    );

    let vault = vault();
    let lists = [stored_list_with_uuids(
        &vault,
        &[other.device_pubkey],
        &[writer.device_uuid().expect("writer device UUID")],
        None,
    )];
    assert!(
        reader
            .trust_lists(&vault.pubkey, &lists)
            .expect("a valid list")
    );
    assert_eq!(reader.verify_column(&preimage(&hlc), &sig), Verdict::Valid);
}

#[test]
fn a_trusted_key_cannot_sign_a_change_as_another_device() {
    let device_a = DeviceKeys::generate();
    let device_b = DeviceKeys::generate();
    let writer = signer_with(&device_a);
    let reader = signer_with(&device_b);
    let a_uuid = writer.device_uuid().expect("device A UUID");
    let b_uuid = reader.device_uuid().expect("device B UUID");
    let vault = vault();
    let list = DeviceList {
        vault: vault.pubkey,
        generation: 1,
        devices: vec![
            listed_as(device_a.device_pubkey, a_uuid, 1),
            listed_as(device_b.device_pubkey, b_uuid, 2),
        ],
        removed: Vec::new(),
        issued_by: [0; 32],
        issued_at: 1,
        base_list_hash: None,
    };
    let signed = sign_list(list, &vault.secret).expect("sign device list");
    let stored = StoredList {
        hash: signed.hash.to_vec(),
        generation: 1,
        payload: signed.payload,
        signature: signed.signature.to_vec(),
    };
    reader
        .trust_lists(&vault.pubkey, &[stored])
        .expect("trust the device list");

    let b_node = u128::from_le_bytes(*b_uuid.as_bytes());
    let forged_hlc = format!("123/{b_node:x}");
    // A claim of authorship (format one) for another device's origin stays invalid; signing that
    // origin through the provider makes an attestation instead (column_signer_attest_tests.rs).
    let signature = signing::sign(
        Domain::Column,
        &preimage(&forged_hlc),
        &device_a.device_secret,
    )
    .expect("device A signs the forged origin");
    let mut forged = vec![FORMAT_V1];
    forged.extend_from_slice(&device_a.device_pubkey);
    forged.extend_from_slice(&signature);
    let forged = JsonValue::String(keys::hex(&forged));
    assert_eq!(
        reader.verify_column(&preimage(&forged_hlc), &forged),
        Verdict::Invalid
    );

    let a_node = u128::from_le_bytes(*a_uuid.as_bytes());
    let valid_hlc = format!("123/{a_node:x}");
    let valid = writer
        .sign_column(&preimage(&valid_hlc))
        .expect("device A signs its own origin");
    let valid = JsonValue::String(keys::hex(&valid));
    assert_eq!(
        reader.verify_column(&preimage(&valid_hlc), &valid),
        Verdict::Valid
    );
}

#[test]
fn a_removed_device_counts_up_to_its_limit_and_is_invalid_after_it() {
    let removed = DeviceKeys::generate();
    let main = DeviceKeys::generate();
    let writer = signer_with(&removed);
    let reader = signer_with(&main);
    let vault = vault();
    let removed_uuid = writer.device_uuid().expect("removed device UUID");
    let main_uuid = reader.device_uuid().expect("main device UUID");
    let removed_node = u128::from_le_bytes(*removed_uuid.as_bytes());
    let limit = format!("200/{removed_node:x}");
    let lists = [stored_list_with_uuids(
        &vault,
        &[main.device_pubkey, removed.device_pubkey],
        &[main_uuid, removed_uuid],
        Some((removed.device_pubkey, &limit)),
    )];
    reader
        .trust_lists(&vault.pubkey, &lists)
        .expect("a valid list");

    for (time, verdict) in [
        (150, Verdict::Valid),
        (200, Verdict::Valid),
        (201, Verdict::Invalid),
    ] {
        let hlc = format!("{time}/{removed_node:x}");
        let sig = sign(&writer, &hlc);
        assert_eq!(
            reader.verify_column(&preimage(&hlc), &sig),
            verdict,
            "{hlc}"
        );
    }
}

#[test]
fn a_changed_column_or_a_malformed_signature_is_invalid() {
    let signer = signer_with(&DeviceKeys::generate());
    let hlc = hlc_for(&signer, 100);
    let sig = sign(&signer, &hlc);
    let changed_hlc = hlc_for(&signer, 101);
    assert_eq!(
        signer.verify_column(&preimage(&changed_hlc), &sig),
        Verdict::Invalid
    );

    let hex = sig.as_str().expect("hex").to_string();
    let mut wrong_format = hex.clone();
    wrong_format.replace_range(0..2, "02");
    for malformed in [
        JsonValue::Null,
        json!(42),
        json!("zz"),
        json!(&hex[..hex.len() - 2]),
        json!(wrong_format),
    ] {
        assert_eq!(
            signer.verify_column(&preimage(&hlc), &malformed),
            Verdict::Invalid,
            "{malformed}"
        );
    }
}

#[test]
fn without_a_key_nothing_is_signed() {
    let signer = DeviceSigner::new();
    assert!(signer.sign_column(&preimage("100/not-a-uuid")).is_err());
    assert_eq!(signer.author_id(), AuthorId::anonymous());
}

#[test]
fn lists_another_vault_key_signed_are_refused_and_change_nothing() {
    let signer = signer_with(&DeviceKeys::generate());
    let before = signer.signers();
    let ours = vault();
    let theirs = vault();
    let list = stored_list(&theirs, &[DeviceKeys::generate().device_pubkey], None);
    assert_eq!(signer.trust_lists(&ours.pubkey, &[list]), Err(NoValidList));
    assert_eq!(signer.trust_lists(&ours.pubkey, &[]), Err(NoValidList));
    assert_eq!(signer.signers(), before);
}

#[test]
fn the_same_lists_twice_change_nothing_the_second_time() {
    let keys = DeviceKeys::generate();
    let signer = signer_with(&keys);
    let vault = vault();
    // The own key was trusted already, and this list names nothing else.
    let lists = [stored_list_with_uuids(
        &vault,
        &[keys.device_pubkey],
        &[signer.device_uuid().expect("own device UUID")],
        None,
    )];
    assert!(!signer.trust_lists(&vault.pubkey, &lists).expect("valid"));
    let second = DeviceKeys::generate().device_pubkey;
    let lists = [stored_list(&vault, &[keys.device_pubkey, second], None)];
    assert!(signer.trust_lists(&vault.pubkey, &lists).expect("valid"));
    assert!(!signer.trust_lists(&vault.pubkey, &lists).expect("valid"));
    assert_eq!(signer.signers().len(), 2);
}

#[test]
fn a_retry_request_is_claimed_once_and_a_newer_one_is_not_lost() {
    let keys = DeviceKeys::generate();
    let signer = signer_with(&keys);
    let vault = vault();
    assert!(!signer.claim_held_retry(), "no signer changed yet");

    let second = DeviceKeys::generate().device_pubkey;
    let lists = [stored_list(&vault, &[keys.device_pubkey, second], None)];
    assert!(signer.trust_lists(&vault.pubkey, &lists).expect("valid"));
    assert!(signer.claim_held_retry(), "the change asks for a retry");
    assert!(
        !signer.claim_held_retry(),
        "claimed, so a second caller skips"
    );

    // Another list arrives while the first retry runs: its request stays for the next call.
    let third = DeviceKeys::generate().device_pubkey;
    let lists = [stored_list(
        &vault,
        &[keys.device_pubkey, second, third],
        None,
    )];
    assert!(signer.trust_lists(&vault.pubkey, &lists).expect("valid"));
    assert!(
        signer.claim_held_retry(),
        "the newer request was not cleared"
    );

    // A retry that failed asks for another attempt.
    signer.restore_held_retry();
    assert!(signer.claim_held_retry());
}

#[test]
fn the_preimage_hlc_is_its_fourth_field() {
    assert_eq!(preimage_hlc(&preimage("123/abc")), Some("123/abc"));
    assert_eq!(preimage_hlc(&[0, 0, 0, 9]), None);
}

#[test]
fn the_provider_of_an_open_vault_is_found_and_knows_whether_it_made_the_key() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_vault(dir.path());
    let installation = crate::identity::read_or_mint_installation_uuid(
        &crate::identity::installation_id_path(dir.path()),
    )
    .expect("installation id");
    let signer = DeviceSigner::of(&db).expect("registered by the bootstrap");
    assert!(
        !signer.take_created_key(Uuid::new_v4()),
        "another installation"
    );
    assert!(
        signer.take_created_key(installation),
        "a fresh vault gets its key now"
    );
    assert!(!signer.take_created_key(installation), "answered once");
    drop(signer);
    drop(db);

    let db = open_vault(dir.path());
    let signer = DeviceSigner::of(&db).expect("registered again");
    assert!(
        !signer.take_created_key(installation),
        "the key was there before"
    );
}

/// The vault's effective list followed by one that also names `added` (with endpoint and device
/// ids made of `tag`), signed with the vault key.
fn next_list_naming(
    db: &Database,
    added: [u8; 32],
    tag: u8,
) -> crate::sync::device_list::SignedList {
    query::read(db, |r| {
        let vault = keys::vault_pubkey(r)?.expect("vault key");
        let secret = keys::vault_secret(r)?.expect("vault secret");
        let valid =
            crate::sync::device_list::valid_lists(&crate::sync::device_list::load_all(r)?, &vault);
        let effective = crate::sync::device_list::effective(&valid)
            .expect("first list")
            .clone();
        let mut devices = effective.list.devices.clone();
        devices.push(listed(added, tag));
        let next = DeviceList {
            generation: effective.list.generation + 1,
            base_list_hash: Some(effective.hash),
            devices,
            ..effective.list.clone()
        };
        Ok(sign_list(next, &secret).expect("sign list"))
    })
    .expect("read the lists")
}

#[test]
fn a_list_this_device_writes_is_trusted_once_the_write_commits() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_vault(dir.path());
    let installation = crate::identity::read_or_mint_installation_uuid(
        &crate::identity::installation_id_path(dir.path()),
    )
    .expect("installation id");
    crate::sync::genesis::ensure_sync_state(&db, installation, true).expect("genesis");
    let signer = DeviceSigner::of(&db).expect("registered by the bootstrap");

    let plain = DeviceKeys::generate().device_pubkey;
    let list = next_list_naming(&db, plain, 0xa1);
    db.write(|tx| crate::sync::device_list::insert(tx, &list))
        .expect("store without a reload");
    assert_eq!(
        signer.signers().get(&plain),
        None,
        "a plain write reloads nothing"
    );

    let added = DeviceKeys::generate().device_pubkey;
    let list = next_list_naming(&db, added, 0xa2);
    write_and_reload(&db, |tx| crate::sync::device_list::insert(tx, &list)).expect("store");
    assert_eq!(signer.signers().get(&added), Some(&Signer::Trusted));
    assert_eq!(signer.signers().get(&plain), Some(&Signer::Trusted));
}

#[test]
fn a_write_that_rolls_back_trusts_nothing_new() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = open_vault(dir.path());
    let installation = crate::identity::read_or_mint_installation_uuid(
        &crate::identity::installation_id_path(dir.path()),
    )
    .expect("installation id");
    crate::sync::genesis::ensure_sync_state(&db, installation, true).expect("genesis");
    let signer = DeviceSigner::of(&db).expect("registered by the bootstrap");
    let before = signer.signers();

    let added = DeviceKeys::generate().device_pubkey;
    let list = next_list_naming(&db, added, 0xa1);
    let result: haex_crdt::Result<()> = write_and_reload(&db, |tx| {
        crate::sync::device_list::insert(tx, &list)?;
        Err(haex_crdt::Error::consumer("rolled back"))
    });
    assert!(result.is_err());
    assert_eq!(signer.signers(), before);
}
