//! DEPS-1 of #1336: a catalog download is installed only with the size and hash its entry pins.

use super::{discard_on_error, verified_sha256, PinnedFile};
use crate::error::HaexError;
use crate::models::hash::sha256_file;

/// A staged file with `bytes`, and the pin that names exactly it.
fn staged(bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf, PinnedFile) {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("model.gguf");
    std::fs::write(&path, bytes).expect("staged bytes");
    let pin = PinnedFile {
        size_bytes: bytes.len() as u64,
        sha256: sha256_file(&path).expect("hash"),
    };
    (dir, path, pin)
}

#[test]
fn the_pinned_file_is_taken_with_its_hash() {
    let (_dir, path, pin) = staged(b"pinned model");
    let hash = verified_sha256("m", &path, Some(&pin)).expect("verified");
    assert_eq!(hash, pin.sha256);
}

#[test]
fn a_file_of_another_size_is_refused() {
    let (_dir, path, mut pin) = staged(b"pinned model");
    pin.size_bytes += 1;
    let refused = verified_sha256("m", &path, Some(&pin)).expect_err("another size");
    assert!(
        matches!(refused, HaexError::ModelDownload { .. }),
        "{refused:?}"
    );
}

#[test]
fn a_file_of_the_same_size_and_another_hash_is_refused() {
    let (_dir, path, mut pin) = staged(b"pinned model");
    pin.sha256 = "0".repeat(64);
    let refused = verified_sha256("m", &path, Some(&pin)).expect_err("another hash");
    assert!(
        matches!(
            &refused,
            HaexError::ModelIntegrityMismatch { model_id, expected_sha256, .. }
                if model_id == "m" && expected_sha256 == &pin.sha256
        ),
        "{refused:?}"
    );
}

#[test]
fn a_file_without_a_pin_is_taken_as_it_is() {
    let (_dir, path, pin) = staged(b"imported model");
    assert_eq!(verified_sha256("m", &path, None).expect("hash"), pin.sha256);
}

#[tokio::test]
async fn a_failed_transfer_leaves_no_partial_file() {
    let dir = tempfile::tempdir().expect("dir");
    let staging = dir.path().join("model.staging");
    let part = dir.path().join("model.staging.part");
    std::fs::write(&part, b"half").expect("partial file");

    let failed: Result<(), _> = Err(HaexError::VaultClosed);
    assert!(discard_on_error(failed, &staging).await.is_err());

    assert!(!part.exists());
}
