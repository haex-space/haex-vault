//! Tests of the `files` suite (spec 111 T025): the file calls of the operating system, in a
//! scratch folder, and the skip of the big file when the disk is too full.

use std::sync::Arc;

use super::files::{byte_at, suite, too_little_space, write_pattern, Scratch};
use super::{Env, FreeBytes};
use crate::selftest::suite::{validate, Outcome, Progress};

fn env(scratch: &std::path::Path) -> Env {
    Env {
        scratch: scratch.to_path_buf(),
        big_file_bytes: 4 * 1024 * 1024,
        ..Env::default()
    }
}

async fn run(env: &Env, id: &str) -> Outcome {
    let suite = suite(env);
    let check = suite
        .checks
        .iter()
        .find(|check| check.id == id)
        .unwrap_or_else(|| panic!("no check {id}"));
    (check.run)(Progress::default()).await
}

#[tokio::test]
async fn the_checks_pass_on_this_system_and_leave_no_file_behind() {
    let dir = tempfile::tempdir().expect("scratch");
    let env = env(dir.path());
    let suite = suite(&env);
    validate(std::slice::from_ref(&suite)).expect("a usable suite");
    for check in &suite.checks {
        let outcome = (check.run)(Progress::default()).await;
        match outcome {
            Outcome::Passed
            | Outcome::PassedWithDetail { .. }
            | Outcome::Skipped { .. }
            | Outcome::NotApplicable { .. } => {}
            other => panic!("{}: {other:?}", check.id),
        }
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).expect("scratch").count(),
        0,
        "every check removed its files"
    );
}

#[tokio::test]
async fn offsets_and_the_link_swap_really_pass_where_the_system_allows_links() {
    let dir = tempfile::tempdir().expect("scratch");
    let env = env(dir.path());
    assert_eq!(run(&env, "files.offsets").await, Outcome::Passed);
    #[cfg(unix)]
    assert!(matches!(
        run(&env, "files.link_swap").await,
        Outcome::Passed | Outcome::NotApplicable { .. }
    ));
}

#[tokio::test]
async fn free_paths_do_not_apply_without_the_android_permission_call() {
    let dir = tempfile::tempdir().expect("scratch");
    match run(&env(dir.path()), "files.free_paths").await {
        Outcome::NotApplicable { reason } => assert!(reason.contains("Android"), "{reason}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn with_the_permission_granted_free_paths_do_not_apply() {
    let dir = tempfile::tempdir().expect("scratch");
    let mut env = env(dir.path());
    env.all_files_access = Some(Arc::new(|| Ok(true)));
    assert!(matches!(
        run(&env, "files.free_paths").await,
        Outcome::NotApplicable { .. }
    ));
}

#[tokio::test]
async fn a_disk_with_too_little_room_skips_the_big_file_with_the_reason_and_the_free_space() {
    let dir = tempfile::tempdir().expect("scratch");
    let mut env = env(dir.path());
    // 5 MiB free for a file of 4 MiB: the margin of the same size is missing.
    env.free_bytes = Arc::new(|_| Some(5 * 1024 * 1024));
    match run(&env, "files.big_file").await {
        Outcome::Skipped { reason } => {
            assert!(
                reason.contains("8 MiB") && reason.contains("5 MiB"),
                "{reason}"
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read_dir(dir.path()).expect("scratch").count(), 0);
}

#[test]
fn a_disk_whose_free_space_is_unknown_is_not_refused() {
    let unknown: FreeBytes = Arc::new(|_| None);
    assert_eq!(
        too_little_space(&unknown, std::path::Path::new("."), u64::MAX),
        None
    );
}

#[test]
fn file_pattern_differs_across_the_previous_repeat_boundary() {
    assert_ne!(byte_at(17), byte_at(17 + 2 * 1024 * 1024));
}

#[test]
fn the_pattern_is_written_in_full_and_scratch_is_removed_with_its_guard() {
    let dir = tempfile::tempdir().expect("dir");
    let scratch = Scratch::new(dir.path(), "x").expect("scratch");
    let file = scratch.path().join("p.bin");
    write_pattern(&file, 2_500_000).expect("write");
    let bytes = std::fs::read(&file).expect("read");
    assert_eq!(bytes.len(), 2_500_000);
    assert_eq!(bytes[1_048_576], byte_at(1_048_576));
    let path = scratch.path().to_path_buf();
    drop(scratch);
    assert!(!path.exists());
}
