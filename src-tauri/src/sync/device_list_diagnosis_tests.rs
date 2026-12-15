use uuid::Uuid;

use super::*;
use crate::sync::keys::random_secret_key;
use crate::sync::signing::xonly_public_key;

struct Vault {
    secret: zeroize::Zeroizing<[u8; 32]>,
    pubkey: [u8; 32],
}

fn vault() -> Vault {
    let secret = random_secret_key();
    let pubkey = xonly_public_key(&secret).expect("public key");
    Vault { secret, pubkey }
}

fn main_device() -> ListedDevice {
    ListedDevice {
        device_pubkey: xonly_public_key(&[1; 32]).expect("device key"),
        endpoint_id: [1; 32],
        role: Role::Main,
        vault_device_uuid: Uuid::from_bytes([1; 16]),
        name_sealed: vec![1],
        added_at: 1,
    }
}

fn signed(vault: &Vault, generation: u64, base: Option<[u8; 32]>) -> SignedList {
    let list = DeviceList {
        vault: vault.pubkey,
        generation,
        devices: vec![main_device()],
        removed: Vec::new(),
        issued_by: [0; 32],
        issued_at: generation,
        base_list_hash: base,
    };
    sign_list(list, &vault.secret).expect("sign")
}

fn stored(signed: &SignedList) -> StoredList {
    StoredList {
        hash: signed.hash.to_vec(),
        generation: i64::try_from(signed.list.generation).expect("generation"),
        payload: signed.payload.clone(),
        signature: signed.signature.to_vec(),
    }
}

#[test]
fn a_list_on_a_valid_base_says_valid() {
    let v = vault();
    let first = signed(&v, 1, None);
    let second = signed(&v, 2, Some(first.hash));

    let line = explain(&[stored(&first), stored(&second)], &v.pubkey, &second.hash);

    assert_eq!(
        line,
        "lists in the snapshot: 2 (generations 1, 2); passing their own check: 2; valid together: \
         2; the new list: generation 2, valid"
    );
}

#[test]
fn a_base_list_that_never_arrived_is_named() {
    let v = vault();
    let first = signed(&v, 1, None);
    let second = signed(&v, 2, Some(first.hash));

    let line = explain(&[stored(&second)], &v.pubkey, &second.hash);

    assert!(
        line.contains("lists in the snapshot: 1 (generations 2)"),
        "{line}"
    );
    assert!(line.contains("valid together: 0"), "{line}");
    assert!(
        line.contains("generation 2, its base list is not among the stored lists"),
        "{line}"
    );
}

#[test]
fn a_base_list_with_a_bad_signature_is_named() {
    let v = vault();
    let first = signed(&v, 1, None);
    let second = signed(&v, 2, Some(first.hash));
    let mut broken = stored(&first);
    broken.signature = vec![0; 64];

    let line = explain(&[broken, stored(&second)], &v.pubkey, &second.hash);

    assert!(line.contains("passing their own check: 1"), "{line}");
    assert!(
        line.contains(
            "its base list fails its own check: the vault identity's signature does not verify"
        ),
        "{line}"
    );
}

#[test]
fn a_list_of_another_vault_among_the_rows_is_not_counted_valid() {
    let v = vault();
    let other = vault();
    let first = signed(&v, 1, None);
    let foreign = signed(&other, 1, None);

    let line = explain(&[stored(&first), stored(&foreign)], &v.pubkey, &first.hash);

    assert!(line.contains("lists in the snapshot: 2"), "{line}");
    assert!(line.contains("passing their own check: 1"), "{line}");
    assert!(line.contains("valid together: 1"), "{line}");
}

#[test]
fn a_new_list_that_is_not_stored_is_named() {
    let v = vault();
    let first = signed(&v, 1, None);

    let line = explain(&[stored(&first)], &v.pubkey, &[7; 32]);

    assert!(line.ends_with("the new list: it is not stored"), "{line}");
}

#[test]
fn no_list_at_all_says_none() {
    let v = vault();

    let line = explain(&[], &v.pubkey, &[7; 32]);

    assert!(line.contains("lists in the snapshot: 0 (none)"), "{line}");
}

#[test]
fn many_generations_are_cut_and_counted() {
    let v = vault();
    let mut rows = Vec::new();
    let mut base = None;
    for generation in 1..=15 {
        let list = signed(&v, generation, base);
        base = Some(list.hash);
        rows.push(stored(&list));
    }

    let line = explain(&rows, &v.pubkey, &[7; 32]);

    assert!(
        line.contains("generations 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 and 3 more"),
        "{line}"
    );
}

#[test]
fn the_line_carries_no_hash_and_no_key() {
    let v = vault();
    let first = signed(&v, 1, None);
    let second = signed(&v, 2, Some(first.hash));

    let line = explain(&[stored(&second)], &v.pubkey, &second.hash);
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();

    assert!(!line.contains(&hex(&first.hash[..4])), "{line}");
    assert!(!line.contains(&hex(&v.pubkey[..4])), "{line}");
}
