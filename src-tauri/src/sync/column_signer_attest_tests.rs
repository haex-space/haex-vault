//! The attested column format of spec 118 (US4, research R12, contracts/column-signature.md).

use uuid::Uuid;

use super::tests::{preimage, signer_with, stored_list_with_uuids, vault};
use super::*;

/// A device of a vault: its keys, its signer and the vault device uuid the signer was registered
/// under.
struct Device {
    keys: DeviceKeys,
    signer: DeviceSigner,
    uuid: Uuid,
}

fn device() -> Device {
    let keys = DeviceKeys::generate();
    let signer = signer_with(&keys);
    let uuid = signer.device_uuid().expect("a registered device");
    Device { keys, signer, uuid }
}

/// An HLC whose origin is `device`, as haex-crdt writes it: the uuid as a little-endian `u128`.
fn hlc_of(device: &Device, time: u64) -> String {
    let node = u128::from_le_bytes(*device.uuid.as_bytes());
    format!("{time}/{node:x}")
}

/// `reader` trusting the devices `listed`, with `removed` removed up to `limit`.
fn trusting(reader: &Device, listed: &[&Device], removed: Option<(&Device, &str)>) {
    let vault = vault();
    let keys: Vec<[u8; 32]> = listed.iter().map(|d| d.keys.device_pubkey).collect();
    let uuids: Vec<Uuid> = listed.iter().map(|d| d.uuid).collect();
    let list = stored_list_with_uuids(
        &vault,
        &keys,
        &uuids,
        removed.map(|(d, limit)| (d.keys.device_pubkey, limit)),
    );
    reader
        .signer
        .trust_lists(&vault.pubkey, &[list])
        .expect("a valid list");
}

fn as_json(bytes: &[u8]) -> JsonValue {
    JsonValue::String(keys::hex(bytes))
}

/// A signature of `format` by `device` over `preimage`, made by hand in `domain`.
fn forged(device: &Device, format: u8, domain: Domain, preimage: &[u8]) -> JsonValue {
    let signature =
        signing::sign(domain, preimage, &device.keys.device_secret).expect("a signature");
    let mut bytes = vec![format];
    bytes.extend_from_slice(&device.keys.device_pubkey);
    bytes.extend_from_slice(&signature);
    as_json(&bytes)
}

#[test]
fn a_column_of_another_origin_is_signed_as_an_attestation() {
    let author = device();
    let voucher = device();
    trusting(&voucher, &[&author, &voucher], None);
    let hlc = hlc_of(&author, 100);
    let bytes = voucher.signer.sign_column(&preimage(&hlc)).expect("sign");
    assert_eq!(bytes.len(), SIGNATURE_LEN);
    assert_eq!(bytes[0], FORMAT_V2);
    assert_eq!(&bytes[1..33], &voucher.keys.device_pubkey);
    let signature: [u8; 64] = bytes[33..].try_into().expect("64 bytes");
    let pubkey = voucher.keys.device_pubkey;
    signing::verify(
        Domain::ColumnAttestation,
        &preimage(&hlc),
        &signature,
        &pubkey,
    )
    .expect("verifies under the attestation tag");
    signing::verify(Domain::Column, &preimage(&hlc), &signature, &pubkey)
        .expect_err("not under the column tag");
}

#[test]
fn unknown_foreign_columns_are_only_attested_before_an_effective_list_exists() {
    let author = device();
    let voucher = device();
    let hlc = hlc_of(&author, 100);
    let bytes = voucher
        .signer
        .sign_column(&preimage(&hlc))
        .expect("a legacy store without a valid list can finish its signature upgrade");
    assert_eq!(bytes[0], FORMAT_V2);
    let sig = as_json(&bytes);
    assert_eq!(
        voucher.signer.verify_column(&preimage(&hlc), &sig),
        Verdict::UnknownSigner
    );

    trusting(&voucher, &[&voucher], None);
    assert!(voucher.signer.sign_column(&preimage(&hlc)).is_err());
}

#[test]
fn a_column_of_the_own_origin_stays_format_one_and_an_unbound_origin_is_not_signed() {
    let device = device();
    let bytes = device
        .signer
        .sign_column(&preimage(&hlc_of(&device, 100)))
        .expect("sign own origin");
    assert_eq!(bytes[0], FORMAT_V1);
    assert!(device
        .signer
        .sign_column(&preimage("100/not-a-uuid"))
        .is_err());
}

#[test]
fn a_preimage_without_an_hlc_is_not_signed() {
    let device = device();
    assert!(device.signer.sign_column(b"not a preimage").is_err());
}

#[test]
fn an_attestation_of_a_device_of_the_vault_is_valid_for_every_reader() {
    let author = device();
    let voucher = device();
    let reader = device();
    trusting(&voucher, &[&author, &voucher, &reader], None);
    trusting(&reader, &[&author, &voucher, &reader], None);
    let hlc = hlc_of(&author, 100);
    let sig = as_json(&voucher.signer.sign_column(&preimage(&hlc)).expect("sign"));
    assert_eq!(
        reader.signer.verify_column(&preimage(&hlc), &sig),
        Verdict::Valid
    );
}

#[test]
fn an_attestation_of_a_key_no_list_names_waits_for_a_list() {
    let author = device();
    let voucher = device();
    let reader = device();
    let hlc = hlc_of(&author, 100);
    let sig = forged(
        &voucher,
        FORMAT_V2,
        Domain::ColumnAttestation,
        &preimage(&hlc),
    );
    assert_eq!(
        reader.signer.verify_column(&preimage(&hlc), &sig),
        Verdict::UnknownSigner
    );
    trusting(&reader, &[&author, &voucher, &reader], None);
    assert_eq!(
        reader.signer.verify_column(&preimage(&hlc), &sig),
        Verdict::Valid
    );
}

#[test]
fn an_attestation_waits_for_a_list_that_names_its_author() {
    let author = device();
    let voucher = device();
    let reader = device();
    trusting(&reader, &[&voucher, &reader], None);
    let hlc = hlc_of(&author, 100);
    let sig = forged(
        &voucher,
        FORMAT_V2,
        Domain::ColumnAttestation,
        &preimage(&hlc),
    );
    assert_eq!(
        reader.signer.verify_column(&preimage(&hlc), &sig),
        Verdict::UnknownSigner
    );
    trusting(&reader, &[&author, &voucher, &reader], None);
    assert_eq!(
        reader.signer.verify_column(&preimage(&hlc), &sig),
        Verdict::Valid
    );
}

#[test]
fn an_active_device_may_vouch_for_a_removed_author_only_through_its_limit() {
    let author = device();
    let voucher = device();
    let reader = device();
    let limit = hlc_of(&author, 500);
    for member in [&voucher, &reader] {
        trusting(
            member,
            &[&author, &voucher, &reader],
            Some((&author, &limit)),
        );
    }

    let before = hlc_of(&author, 500);
    let sig = as_json(
        &voucher
            .signer
            .sign_column(&preimage(&before))
            .expect("sign"),
    );
    assert_eq!(
        reader.signer.verify_column(&preimage(&before), &sig),
        Verdict::Valid
    );

    let after = hlc_of(&author, 501);
    assert!(voucher.signer.sign_column(&preimage(&after)).is_err());
    let sig = forged(
        &voucher,
        FORMAT_V2,
        Domain::ColumnAttestation,
        &preimage(&after),
    );
    assert_eq!(
        reader.signer.verify_column(&preimage(&after), &sig),
        Verdict::Invalid
    );
}

#[test]
fn a_removed_local_signer_can_only_sign_its_own_columns_through_its_limit() {
    let author = device();
    let signer = device();
    let reader = device();
    let limit = hlc_of(&signer, 500);
    trusting(
        &signer,
        &[&author, &signer, &reader],
        Some((&signer, &limit)),
    );

    let at_limit = hlc_of(&signer, 500);
    let sig = as_json(
        &signer
            .signer
            .sign_column(&preimage(&at_limit))
            .expect("the removal limit is inclusive"),
    );
    trusting(
        &reader,
        &[&author, &signer, &reader],
        Some((&signer, &limit)),
    );
    assert_eq!(
        reader.signer.verify_column(&preimage(&at_limit), &sig),
        Verdict::Valid
    );

    let after_limit = hlc_of(&signer, 501);
    assert!(signer.signer.sign_column(&preimage(&after_limit)).is_err());
}

#[test]
fn an_attestation_of_a_removed_device_is_invalid_whatever_the_hlc() {
    let author = device();
    let voucher = device();
    let reader = device();
    trusting(
        &reader,
        &[&author, &reader],
        Some((&voucher, "999/not-a-uuid")),
    );
    for time in [1, 500, 999] {
        let hlc = hlc_of(&author, time);
        let sig = forged(
            &voucher,
            FORMAT_V2,
            Domain::ColumnAttestation,
            &preimage(&hlc),
        );
        assert_eq!(
            reader.signer.verify_column(&preimage(&hlc), &sig),
            Verdict::Invalid,
            "time {time}"
        );
    }
}

#[test]
fn an_author_cannot_attest_its_own_column() {
    let author = device();
    let reader = device();
    trusting(&reader, &[&author, &reader], None);
    let hlc = hlc_of(&author, 100);
    let sig = forged(
        &author,
        FORMAT_V2,
        Domain::ColumnAttestation,
        &preimage(&hlc),
    );
    assert_eq!(
        reader.signer.verify_column(&preimage(&hlc), &sig),
        Verdict::Invalid
    );
}

#[test]
fn an_attestation_needs_an_origin_that_reads_as_a_device() {
    let voucher = device();
    let reader = device();
    trusting(&reader, &[&voucher, &reader], None);
    for hlc in ["100/not-a-uuid", "100/"] {
        let sig = forged(
            &voucher,
            FORMAT_V2,
            Domain::ColumnAttestation,
            &preimage(hlc),
        );
        assert_eq!(
            reader.signer.verify_column(&preimage(hlc), &sig),
            Verdict::Invalid,
            "{hlc}"
        );
    }
}

#[test]
fn format_one_with_an_unbound_origin_is_invalid() {
    let author = device();
    let reader = device();
    trusting(&reader, &[&author, &reader], None);
    let hlc = "100/not-a-uuid";
    let sig = forged(&author, FORMAT_V1, Domain::Column, &preimage(hlc));
    assert_eq!(
        reader.signer.verify_column(&preimage(hlc), &sig),
        Verdict::Invalid
    );
}

#[test]
fn a_changed_value_breaks_an_attestation() {
    let author = device();
    let voucher = device();
    let reader = device();
    trusting(&voucher, &[&author, &voucher, &reader], None);
    trusting(&reader, &[&author, &voucher, &reader], None);
    let hlc = hlc_of(&author, 100);
    let sig = as_json(&voucher.signer.sign_column(&preimage(&hlc)).expect("sign"));
    let other = haex_crdt::column_sig_preimage_from_parts(
        "chat_threads",
        r#"{"id":"t1"}"#,
        "title",
        &hlc,
        &serde_json::json!("changed"),
    );
    assert_eq!(reader.signer.verify_column(&other, &sig), Verdict::Invalid);
}

#[test]
fn format_one_of_a_signer_who_is_not_the_author_stays_invalid() {
    let author = device();
    let voucher = device();
    let reader = device();
    trusting(&reader, &[&author, &voucher, &reader], None);
    let hlc = hlc_of(&author, 100);
    let sig = forged(&voucher, FORMAT_V1, Domain::Column, &preimage(&hlc));
    assert_eq!(
        reader.signer.verify_column(&preimage(&hlc), &sig),
        Verdict::Invalid
    );
}

#[test]
fn one_format_never_verifies_as_the_other() {
    let author = device();
    let voucher = device();
    let reader = device();
    trusting(&voucher, &[&author, &voucher, &reader], None);
    trusting(&reader, &[&author, &voucher, &reader], None);
    let foreign = hlc_of(&author, 100);
    let own = hlc_of(&voucher, 100);

    // The signature of an attestation, announced as format one: wrong format for a foreign origin.
    let sig = forged(
        &voucher,
        FORMAT_V1,
        Domain::ColumnAttestation,
        &preimage(&foreign),
    );
    assert_eq!(
        reader.signer.verify_column(&preimage(&foreign), &sig),
        Verdict::Invalid
    );
    // The signature of the own origin, announced as an attestation: wrong tag and own origin.
    let sig = forged(&voucher, FORMAT_V2, Domain::Column, &preimage(&own));
    assert_eq!(
        reader.signer.verify_column(&preimage(&own), &sig),
        Verdict::Invalid
    );
    // The signature of a column, announced as an attestation of a foreign origin: wrong tag.
    let sig = forged(&voucher, FORMAT_V2, Domain::Column, &preimage(&foreign));
    assert_eq!(
        reader.signer.verify_column(&preimage(&foreign), &sig),
        Verdict::Invalid
    );
}

#[test]
fn an_unknown_version_byte_is_invalid() {
    let author = device();
    let reader = device();
    trusting(&reader, &[&author, &reader], None);
    let hlc = hlc_of(&author, 100);
    let sig = forged(&author, 0x03, Domain::Column, &preimage(&hlc));
    assert_eq!(
        reader.signer.verify_column(&preimage(&hlc), &sig),
        Verdict::Invalid
    );
}

#[test]
fn an_attestation_of_a_removed_authors_value_counts_up_to_the_authors_limit() {
    let author = device();
    let voucher = device();
    let reader = device();
    // The list binds the removed device to a fixed uuid, which is the origin of the values.
    trusting(&reader, &[&voucher, &reader], Some((&author, "500/0")));
    let node = u128::from_le_bytes([0xee; 16]);
    for (time, verdict) in [
        (100, Verdict::Valid),
        (499, Verdict::Valid),
        (501, Verdict::Invalid),
        (10_000, Verdict::Invalid),
    ] {
        let hlc = format!("{time}/{node:x}");
        let sig = as_json(&voucher.signer.sign_column(&preimage(&hlc)).expect("sign"));
        assert_eq!(
            reader.signer.verify_column(&preimage(&hlc), &sig),
            verdict,
            "time {time}"
        );
    }
}
