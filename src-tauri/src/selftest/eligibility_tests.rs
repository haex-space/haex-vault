//! Tests of the gate (spec 111 T010): it answers from developer mode and the one declaration row,
//! and a refused attempt leaves the vault file as it was (SC-003).

use std::path::Path;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::declaration;
use super::eligibility::{check, Eligibility, Refusal};
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::{VaultDb, VaultGate};

fn vault() -> (tempfile::TempDir, VaultDb) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    (dir, vault)
}

fn gate(vault: &VaultDb, developer_mode: bool) -> Eligibility {
    vault
        .read_blocking(move |q| check(q, developer_mode))
        .expect("gate")
}

fn digest(path: &Path) -> Vec<u8> {
    Sha256::digest(std::fs::read(path).expect("vault file")).to_vec()
}

#[test]
fn developer_mode_off_refuses_even_a_declared_vault() {
    let (_dir, vault) = vault();
    vault
        .write_blocking(|tx| declaration::declare(tx, false, 5))
        .expect("declare");
    assert_eq!(
        gate(&vault, false),
        Eligibility::Refused(Refusal::DeveloperModeOff)
    );
}

#[test]
fn an_ordinary_vault_is_refused_with_the_reason() {
    let (_dir, vault) = vault();
    assert_eq!(
        gate(&vault, true),
        Eligibility::Refused(Refusal::NotATestVault)
    );
}

#[test]
fn a_declared_vault_is_eligible_until_the_declaration_ends() {
    let (_dir, vault) = vault();
    vault
        .write_blocking(|tx| declaration::declare(tx, false, 5))
        .expect("declare");
    assert_eq!(gate(&vault, true), Eligibility::Declared);

    vault
        .write_blocking(|tx| declaration::undeclare(tx, false))
        .expect("undeclare");
    assert_eq!(
        gate(&vault, true),
        Eligibility::Refused(Refusal::NotATestVault)
    );
}

#[test]
fn a_refused_attempt_leaves_the_vault_file_byte_for_byte_the_same() {
    let (dir, vault) = vault();
    let file = dir.path().join("vault.db");
    let before = digest(&file);

    assert_eq!(
        gate(&vault, true),
        Eligibility::Refused(Refusal::NotATestVault)
    );
    assert_eq!(
        gate(&vault, false),
        Eligibility::Refused(Refusal::DeveloperModeOff)
    );

    assert_eq!(digest(&file), before, "the gate wrote nothing");
}
