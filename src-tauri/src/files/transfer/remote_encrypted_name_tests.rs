//! No ordinary entry of a storage takes the name of an encrypted folder at its level (spec 048):
//! it would be stored unencrypted and hidden behind that folder.

use std::sync::Arc;

use crate::files::encrypted::ops::create_encrypted_folder;
use crate::files::encrypted::test_support::{transfer, Scene, BUCKET, STORAGE};
use crate::files::encrypted::Scope;
use crate::files::storage_source::StorageFiles;
use crate::files::transfer::local::Outcome;
use crate::files::transfer::remote::Side;
use crate::files::transfer::TransferOp;
use crate::files::FilesErrorCode;
use crate::remote_storage::test_support::access;
use crate::remote_storage::Protocol;

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_never_writes_an_ordinary_entry_beside_an_encrypted_folder_of_its_name() {
    let scene = Scene::new();
    scene.files().create_folder("/", "Privat").await.unwrap();
    create_encrypted_folder(&scene.files(), "/Privat", "Unterlagen")
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let privat = dir.path().join("Privat");
    std::fs::create_dir_all(privat.join("Unterlagen")).unwrap();
    std::fs::write(privat.join("Unterlagen/geheim.txt"), "geheim").unwrap();
    std::fs::write(privat.join("offen.txt"), "offen").unwrap();

    let outcome = transfer(
        TransferOp::Move,
        Side::Device,
        &[privat.to_string_lossy().into_owned()],
        Side::Storage(Arc::new(scene.files())),
        "/",
        None,
        None,
    )
    .await
    .unwrap();

    let Outcome::Failed(error) = outcome else {
        panic!("expected a failure, got {outcome:?}");
    };
    assert_eq!(error.code, FilesErrorCode::Exists);
    let keys = scene.keys();
    assert!(keys.contains(&"Privat/offen.txt".to_owned()), "{keys:?}");
    assert!(
        !keys.iter().any(|key| key.starts_with("Privat/Unterlagen")),
        "{keys:?}"
    );
    assert!(privat.join("Unterlagen/geheim.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn real_folders_count_the_name_of_an_encrypted_folder_as_taken() {
    let scene = Scene::new();
    let db = scene.db.clone();
    let mut webdav = access(BUCKET);
    webdav.location.protocol = Protocol::WebDav;
    let files = StorageFiles::new(scene.fake.clone(), webdav).with_scope(Scope {
        storage_id: STORAGE.to_owned(),
        folders: Arc::clone(&scene.folders),
        vault: Arc::new(move || Ok(db.clone())),
        background: Arc::new(|_| {}),
    });
    create_encrypted_folder(&files, "/", "Unterlagen")
        .await
        .unwrap();
    files.create_folder("/", "Fotos").await.unwrap();

    for error in [
        files.create_folder("/", "Unterlagen").await.unwrap_err(),
        files.create_file("/", "Unterlagen").await.unwrap_err(),
        files.rename("/Fotos", "Unterlagen").await.unwrap_err(),
    ] {
        assert_eq!(error.code, FilesErrorCode::Exists);
    }
}
