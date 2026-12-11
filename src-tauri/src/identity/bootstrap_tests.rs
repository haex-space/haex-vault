use haex_crdt::rusqlite::params;
use haex_crdt::{Database, ScanFilters};

use crate::identity::{installation_id_path, read_or_mint_installation_uuid};
use crate::instances::vault_config::vault_config;
use crate::storage::query;
use crate::sync::column_signer::parse_signature;
use crate::sync::keys;

fn open(dir: &std::path::Path, create: bool, passphrase: &str) -> Database {
    Database::open(vault_config(
        passphrase,
        &dir.join("vault.db"),
        &installation_id_path(dir),
        create,
    ))
    .expect("open the vault")
}

/// The device keys of the vault in `dir` for its installation.
fn device_pubkey(db: &Database, dir: &std::path::Path) -> [u8; 32] {
    let installation =
        read_or_mint_installation_uuid(&installation_id_path(dir)).expect("installation id");
    query::read(db, |r| keys::load_device_keys(r, installation))
        .expect("read keys")
        .expect("the bootstrap stored the device key")
        .device_pubkey
}

/// The public key every scanned column of `table` was signed with.
fn signers_of(db: &Database, table: &str) -> Vec<[u8; 32]> {
    db.scan_table_for_local_changes(table, None, ScanFilters::default())
        .expect("scan")
        .iter()
        .map(|change| {
            let sig = change
                .sig
                .as_ref()
                .and_then(|sig| sig.as_str())
                .expect("every column is signed");
            parse_signature(sig).expect("a column signature").0
        })
        .collect()
}

#[test]
fn a_fresh_vault_signs_its_first_writes_with_the_device_key_of_its_bootstrap() {
    let dir = tempfile::tempdir().expect("tempdir");
    let passphrase = uuid::Uuid::new_v4().to_string();
    let db = open(dir.path(), true, &passphrase);
    let pubkey = device_pubkey(&db, dir.path());
    db.write(|tx| {
        tx.execute(
            "INSERT INTO chat_threads (id, title, created_at, updated_at) VALUES (?1, ?1, 1, 1)",
            params!["t1"],
        )?;
        Ok(())
    })
    .expect("write");
    let signers = signers_of(&db, "chat_threads");
    assert!(!signers.is_empty());
    assert!(signers.iter().all(|key| key == &pubkey));
}

#[test]
fn a_reopened_vault_keeps_its_device_key() {
    let dir = tempfile::tempdir().expect("tempdir");
    let passphrase = uuid::Uuid::new_v4().to_string();
    let db = open(dir.path(), true, &passphrase);
    let first = device_pubkey(&db, dir.path());
    drop(db);
    let db = open(dir.path(), false, &passphrase);
    assert_eq!(device_pubkey(&db, dir.path()), first);
}
