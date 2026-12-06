//! Tests for what the gate asks for (spec 113 FR-013, FR-018): every check that holds means no wait.

use std::path::Path;

use super::{loaded_sha256, missing_checks, versions};
use crate::chat::model_checks::store::{Check, CheckRow, Status, Versions};
use crate::chat::model_checks::SUITE;

fn row(check: Check, sha: &str, versions: Versions) -> CheckRow {
    CheckRow {
        model_id: "m".to_owned(),
        check,
        status: Status::Passed,
        failure_kind: None,
        matched_marker: None,
        duration_ms: 1,
        completion_tokens: None,
        file_sha256: sha.to_owned(),
        versions,
        finished_at: 1,
    }
}

#[test]
fn when_every_check_holds_nothing_is_missing_and_the_model_is_offered_without_a_wait() {
    let rows: Vec<CheckRow> = SUITE.map(|check| row(check, "aaa", versions())).to_vec();

    assert!(missing_checks(&rows, "aaa").is_empty());
}

#[test]
fn a_new_file_or_a_new_version_leaves_the_checks_open() {
    let rows: Vec<CheckRow> = SUITE.map(|check| row(check, "aaa", versions())).to_vec();
    assert_eq!(missing_checks(&rows, "bbb"), SUITE, "a replaced file");

    let old = Versions {
        support: versions().support + 1,
        ..versions()
    };
    let stale: Vec<CheckRow> = SUITE.map(|check| row(check, "aaa", old)).to_vec();
    assert_eq!(
        missing_checks(&stale, "aaa"),
        SUITE,
        "another output support"
    );

    assert_eq!(missing_checks(&[], "aaa"), SUITE, "a model never checked");
}

const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[tokio::test]
async fn a_hash_the_load_just_verified_is_used_without_reading_the_file_again() {
    let sha = loaded_sha256(Path::new("/no/such/file.gguf"), Some("verified")).await;

    assert_eq!(sha.as_deref(), Some("verified"));
}

#[tokio::test]
async fn without_a_verified_hash_the_file_that_was_loaded_is_hashed() {
    // An override load, or a registry hash that is NULL: the key of the results is the file's bytes.
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("model.gguf");
    std::fs::write(&file, b"abc").expect("write");

    let sha = loaded_sha256(&file, None).await;

    assert_eq!(sha.as_deref(), Some(ABC_SHA256));
}

#[tokio::test]
async fn a_file_that_cannot_be_read_gives_no_hash_and_so_no_gate() {
    assert_eq!(
        loaded_sha256(Path::new("/no/such/file.gguf"), None).await,
        None
    );
}
