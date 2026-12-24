use super::*;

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
    let signer = DeviceSigner::of(&db)
        .expect("registry lock")
        .expect("registered by the bootstrap");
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
    let signer = DeviceSigner::of(&db)
        .expect("registry lock")
        .expect("registered again");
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
    let signer = DeviceSigner::of(&db)
        .expect("registry lock")
        .expect("registered by the bootstrap");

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
    let signer = DeviceSigner::of(&db)
        .expect("registry lock")
        .expect("registered by the bootstrap");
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
