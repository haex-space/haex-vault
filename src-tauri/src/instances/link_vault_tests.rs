//! The vault of a link that waits for the main device (spec 106, FR-015): it opens again with its
//! own passphrase and finds the keys it made, a wrong passphrase changes nothing, and finishing or
//! giving up the link takes both markers with it.

use super::*;
use crate::instances::paths::get_pending_marker_path;
use crate::instances::reserve::reserve;

const PASSPHRASE: &str = "a long enough passphrase";

/// A partly filled link vault `name` under `dir`, as `LinkVault::create` makes it.
fn link_vault(dir: &std::path::Path, name: &str) -> LinkVault {
    let db_path = dir.join("vaults").join(name).join("vault.db");
    reserve(&db_path).expect("reserve");
    let id_file = installation_id_path(dir);
    let (db, keys) = open_empty(PASSPHRASE, &db_path, &id_file, "laptop").expect("open");
    LinkVault {
        name: name.to_string(),
        db,
        keys,
        pending_marker: get_pending_marker_path(&db_path),
        db_path,
    }
}

#[test]
fn a_paused_vault_opens_again_with_its_passphrase_and_the_keys_it_made() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = link_vault(dir.path(), "anna");
    vault.mark_paused(1_000).expect("mark");
    let (db_path, keys) = (vault.db_path.clone(), vault.keys.clone());
    drop(vault);

    let (_db, again) =
        reopen_database(PASSPHRASE, &db_path, &installation_id_path(dir.path())).expect("reopen");

    assert_eq!(again.device_pubkey, keys.device_pubkey);
    assert_eq!(again.endpoint_id, keys.endpoint_id);
    assert!(
        paused::is_paused(&db_path),
        "still paused until the link ends"
    );
}

#[test]
fn a_wrong_passphrase_is_refused_and_leaves_the_vault_and_its_marker() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = link_vault(dir.path(), "anna");
    vault.mark_paused(1_000).expect("mark");
    let db_path = vault.db_path.clone();
    drop(vault);

    let refused = reopen_database(
        "another passphrase",
        &db_path,
        &installation_id_path(dir.path()),
    );

    assert!(matches!(refused, Err(HaexError::WrongPassphrase)));
    assert!(db_path.is_file());
    assert!(paused::is_paused(&db_path));
    assert!(reopen_database(PASSPHRASE, &db_path, &installation_id_path(dir.path())).is_ok());
}

#[test]
fn pausing_replaces_the_pending_marker_and_keeping_removes_what_is_left() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = link_vault(dir.path(), "anna");
    let (db_path, pending) = (vault.db_path.clone(), vault.pending_marker.clone());
    assert!(pending.exists());

    vault.mark_paused(1_000).expect("mark");
    assert!(!pending.exists());
    assert!(paused::is_paused(&db_path));
    vault.keep().expect("keep");

    assert!(db_path.is_file(), "the vault stays");
    assert!(!paused::is_paused(&db_path));
    assert!(!pending.exists());
}

#[test]
fn keeping_a_vault_that_never_paused_still_works() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = link_vault(dir.path(), "anna");
    let db_path = vault.db_path.clone();

    vault.keep().expect("keep");

    assert!(db_path.is_file());
    assert!(!get_pending_marker_path(&db_path).exists());
}

#[test]
fn giving_up_a_paused_vault_removes_it_whole() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = link_vault(dir.path(), "anna");
    vault.mark_paused(1_000).expect("mark");

    vault.discard();

    assert!(!dir.path().join("vaults").join("anna").exists());
}
