//! The default of an added column (haex-crdt's baseline HLC `0/1`) belongs to no device, so a
//! device that holds a list still signs it, and every other device still verifies it.

use std::sync::Arc;

use haex_crdt::rusqlite::hooks::{AuthContext, Authorization};
use haex_crdt::rusqlite::params;
use haex_crdt::{GuardedWriteOptions, SqlGuard};

use super::tests::{preimage, signer_with, stored_list_with_uuids, vault};
use super::*;

const SCHEMA: GuardedWriteOptions = GuardedWriteOptions {
    schema_mode: true,
    local: false,
};

fn allow_all() -> SqlGuard {
    SqlGuard {
        authorizer: Arc::new(|_: &AuthContext<'_>| Authorization::Allow),
        progress: None,
        max_value_bytes: None,
    }
}

fn schema_write(db: &Database, statements: &[&str]) -> haex_crdt::Result<()> {
    db.write_guarded_with(&allow_all(), SCHEMA, |tx| {
        for sql in statements {
            tx.execute(sql, params![])?;
        }
        Ok(())
    })
}

/// A vault opened the way the app opens it, with the signer of its bootstrap as the provider, and
/// the first device list its genesis wrote.
fn app_vault(dir: &std::path::Path) -> (Database, DeviceSigner) {
    let bootstrap = crate::identity::HaexBootstrap::new(crate::identity::installation_id_path(dir));
    let config = crate::instances::vault_config::vault_config_with(
        "sync-test-passphrase",
        &dir.join("vault.db"),
        bootstrap,
        true,
    );
    let db = Database::open(config).expect("open vault");
    let installation = crate::identity::read_or_mint_installation_uuid(
        &crate::identity::installation_id_path(dir),
    )
    .expect("installation id");
    crate::sync::genesis::ensure_sync_state(&db, installation, true).expect("genesis");
    let signer = DeviceSigner::of(&db)
        .expect("registry lock")
        .expect("registered by the bootstrap");
    (db, signer)
}

#[test]
fn an_added_column_on_a_table_with_rows_is_signed_when_a_device_list_exists() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (db, signer) = app_vault(dir.path());
    assert!(
        signer.read().expect("signer state").has_effective_list,
        "genesis wrote the device list this test is about"
    );
    schema_write(
        &db,
        &["CREATE TABLE items (id TEXT PRIMARY KEY NOT NULL, label TEXT)"],
    )
    .expect("create");
    db.write_guarded_with(&allow_all(), GuardedWriteOptions::default(), |tx| {
        tx.execute("INSERT INTO items (id, label) VALUES ('a', 'x')", params![])?;
        Ok(())
    })
    .expect("insert");

    schema_write(&db, &["ALTER TABLE items ADD COLUMN tag TEXT"])
        .expect("the baseline of the new column is signed");
}

#[test]
fn the_baseline_of_an_added_column_is_vouched_for_without_an_author() {
    let author = DeviceKeys::generate();
    let voucher = DeviceKeys::generate();
    let (author_signer, voucher_signer) = (signer_with(&author), signer_with(&voucher));
    let (author_uuid, voucher_uuid) = (
        author_signer.device_uuid().expect("registered"),
        voucher_signer.device_uuid().expect("registered"),
    );
    let vault = vault();
    let list = stored_list_with_uuids(
        &vault,
        &[author.device_pubkey, voucher.device_pubkey],
        &[author_uuid, voucher_uuid],
        None,
    );
    for signer in [&author_signer, &voucher_signer] {
        signer
            .trust_lists(&vault.pubkey, std::slice::from_ref(&list))
            .expect("list");
    }

    let hlc = ADDED_COLUMN_BASELINE_HLC;
    let bytes = voucher_signer
        .sign_column(&preimage(hlc))
        .expect("a device with a list signs the baseline");
    assert_eq!(bytes[0], FORMAT_V2, "vouched for, not claimed");
    let sig = JsonValue::String(keys::hex(&bytes));
    assert_eq!(
        author_signer.verify_column(&preimage(hlc), &sig),
        Verdict::Valid
    );
}

#[test]
fn only_the_baseline_is_exempt_from_the_author_check() {
    let keys = DeviceKeys::generate();
    let signer = signer_with(&keys);
    let own = signer.device_uuid().expect("registered");
    let vault = vault();
    let list = stored_list_with_uuids(&vault, &[keys.device_pubkey], &[own], None);
    signer.trust_lists(&vault.pubkey, &[list]).expect("list");

    // The same node part under a real timestamp is a device nobody lists.
    assert!(signer.sign_column(&preimage("5/1")).is_err());
    assert!(signer.sign_column(&preimage("1/1")).is_err());
    assert!(signer.sign_column(&preimage("0/2")).is_err());
}

#[test]
fn a_removed_device_does_not_vouch_for_the_baseline() {
    let removed = DeviceKeys::generate();
    let reader = DeviceKeys::generate();
    let (removed_signer, reader_signer) = (signer_with(&removed), signer_with(&reader));
    let (removed_uuid, reader_uuid) = (
        removed_signer.device_uuid().expect("registered"),
        reader_signer.device_uuid().expect("registered"),
    );
    let vault = vault();
    let list = stored_list_with_uuids(
        &vault,
        &[removed.device_pubkey, reader.device_pubkey],
        &[removed_uuid, reader_uuid],
        Some((removed.device_pubkey, "10/1")),
    );
    reader_signer
        .trust_lists(&vault.pubkey, &[list])
        .expect("list");
    let sig = {
        // Signed by hand: the removed device's own signer no longer trusts itself.
        let signature = signing::sign(
            Domain::ColumnAttestation,
            &preimage(ADDED_COLUMN_BASELINE_HLC),
            &removed.device_secret,
        )
        .expect("signature");
        let mut bytes = vec![FORMAT_V2];
        bytes.extend_from_slice(&removed.device_pubkey);
        bytes.extend_from_slice(&signature);
        JsonValue::String(keys::hex(&bytes))
    };
    assert_eq!(
        reader_signer.verify_column(&preimage(ADDED_COLUMN_BASELINE_HLC), &sig),
        Verdict::Invalid
    );
}
