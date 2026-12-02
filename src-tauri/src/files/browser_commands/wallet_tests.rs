use std::sync::Arc;

use super::*;
use crate::files::encrypted::ops::create_encrypted_folder;
use crate::files::encrypted::test_support::{transfer, Scene};
use crate::files::transfer::remote::Side;
use crate::files::transfer::TransferOp;

/// Puts a file with `bytes` into `folder` of the scene's storage.
async fn put(scene: &Scene, folder: &str, name: &str, bytes: &[u8]) {
    let device = tempfile::tempdir().unwrap();
    let file = device.path().join(name);
    std::fs::write(&file, bytes).unwrap();
    transfer(
        TransferOp::Copy,
        Side::Device,
        &[file.to_string_lossy().into_owned()],
        Side::Storage(Arc::new(scene.files())),
        folder,
        None,
        None,
    )
    .await
    .unwrap();
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[tokio::test]
async fn a_file_of_this_device_is_used_where_it_lies() {
    let device = tempfile::tempdir().unwrap();
    let file = device.path().join("ticket.pkpass");
    std::fs::write(&file, b"PK").unwrap();
    let staged = stage_device(file.clone(), "ticket.pkpass".into(), SharedKind::Pkpass)
        .await
        .unwrap();
    assert!(!staged.copied);
    assert_eq!(staged.path, file.to_string_lossy());
    assert_eq!(
        entries(device.path()),
        vec![file],
        "nothing added or removed"
    );
}

#[tokio::test]
async fn a_folder_of_this_device_is_no_file() {
    let device = tempfile::tempdir().unwrap();
    let refused = stage_device(device.path().to_owned(), "x.pdf".into(), SharedKind::Pdf)
        .await
        .unwrap_err();
    assert_eq!(refused, WalletRefusal::NotAFile);
    let gone = stage_device(
        device.path().join("nope.pdf"),
        "nope.pdf".into(),
        SharedKind::Pdf,
    )
    .await
    .unwrap_err();
    assert_eq!(gone, WalletRefusal::Unreachable);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_a_storage_is_copied_directly_into_the_folder_of_shared_files() {
    let scene = Scene::new();
    put(&scene, "/", "ticket.PKPASS", b"the pass").await;
    let dir = tempfile::tempdir().unwrap();
    let staged = stage_storage(
        &scene.files(),
        "/ticket.PKPASS",
        dir.path(),
        "ticket.PKPASS".into(),
        SharedKind::Pkpass,
    )
    .await
    .unwrap();
    assert!(staged.copied);
    let copy = PathBuf::from(&staged.path);
    assert_eq!(
        copy.parent(),
        Some(dir.path()),
        "directly inside, as `inside` wants"
    );
    assert_eq!(
        copy.extension().unwrap(),
        "pkpass",
        "the ending is kept, in lower case"
    );
    assert_eq!(std::fs::read(&copy).unwrap(), b"the pass");
    assert_eq!(entries(dir.path()), vec![copy]);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_copies_of_one_file_have_two_names() {
    let scene = Scene::new();
    put(&scene, "/", "a.pdf", b"pdf").await;
    let dir = tempfile::tempdir().unwrap();
    let files = scene.files();
    let stage = || {
        stage_storage(
            &files,
            "/a.pdf",
            dir.path(),
            "a.pdf".into(),
            SharedKind::Pdf,
        )
    };
    let (first, second) = (stage().await.unwrap(), stage().await.unwrap());
    assert_ne!(first.path, second.path);
    assert_eq!(entries(dir.path()).len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_over_the_limit_is_refused_and_leaves_no_copy() {
    let scene = Scene::new();
    put(&scene, "/", "big.pdf", &vec![0; MAX_BYTES as usize + 1]).await;
    let dir = tempfile::tempdir().unwrap();
    let refused = stage_storage(
        &scene.files(),
        "/big.pdf",
        dir.path(),
        "big.pdf".into(),
        SharedKind::Pdf,
    )
    .await
    .unwrap_err();
    assert_eq!(refused, WalletRefusal::TooLarge);
    assert!(entries(dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_an_encrypted_folder_is_refused_and_leaves_no_copy() {
    let scene = Scene::new();
    create_encrypted_folder(&scene.files(), "/", "Unterlagen")
        .await
        .unwrap();
    put(&scene, "/Unterlagen", "ticket.pkpass", b"secret").await;
    let dir = tempfile::tempdir().unwrap();
    let refused = stage_storage(
        &scene.files(),
        "/Unterlagen/ticket.pkpass",
        dir.path(),
        "ticket.pkpass".into(),
        SharedKind::Pkpass,
    )
    .await
    .unwrap_err();
    assert_eq!(refused, WalletRefusal::Encrypted);
    assert!(entries(dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_not_there_is_unreachable() {
    let scene = Scene::new();
    let dir = tempfile::tempdir().unwrap();
    let refused = stage_storage(
        &scene.files(),
        "/nope.pdf",
        dir.path(),
        "nope.pdf".into(),
        SharedKind::Pdf,
    )
    .await
    .unwrap_err();
    assert_eq!(refused, WalletRefusal::Unreachable);
    assert!(entries(dir.path()).is_empty());
}

#[test]
fn only_what_the_dialogs_read_has_a_kind() {
    assert_eq!(wallet_kind("a.pkpass"), Some(SharedKind::Pkpass));
    assert_eq!(wallet_kind("a.PDF"), Some(SharedKind::Pdf));
    for name in ["a.png", "a.jpg", "a.jpeg", "a.webp", "a.gif"] {
        assert_eq!(wallet_kind(name), Some(SharedKind::Image), "{name}");
    }
    // The viewer shows these as pictures, the capture does not read them.
    for name in ["a.svg", "a.bmp", "a.avif", "a.txt", "pkpass"] {
        assert_eq!(wallet_kind(name), None, "{name}");
    }
}

#[test]
fn the_copy_keeps_a_clean_ending_only() {
    assert_eq!(ending_of("ticket.PKPASS"), ".pkpass");
    assert_eq!(ending_of("a.b.pdf"), ".pdf");
    assert_eq!(ending_of("noending"), "");
    assert_eq!(ending_of(".hidden"), "");
    assert_eq!(
        ending_of("evil.p/../df"),
        ".df",
        "no separator can get into the name"
    );
    assert_eq!(ending_of("trailing."), "");
}
