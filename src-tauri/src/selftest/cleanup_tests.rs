//! Tests of the cleanup at the start of a vault session (spec 111 T031, R19, FR-018): what a run
//! that was cut off leaves behind goes before anything else runs.

use std::sync::Arc;

use super::cleanup::{at_start, reclaim_old_scratch, reclaim_test_files, scratch_of};
use super::declaration;
use super::extension_files;
use super::run_log::LogLevelControl;
use super::store::{insert_result, insert_run, read_results, read_run, NewRun, ResultRow};
use super::test_support::{turn_async, FakeLevel};
use crate::diagnostic_log::level::LogLevel;
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::{VaultDb, VaultGate};

fn vault() -> (tempfile::TempDir, VaultDb) {
    let (dir, db) = open_test_vault();
    (dir, VaultGate::new().vault_db(Arc::new(db)).unwrap())
}

fn run(id: &str) -> NewRun {
    NewRun {
        run_id: id.to_owned(),
        started_at_ms: 10,
        vault_kind: "custom".to_owned(),
    }
}

fn result() -> ResultRow {
    ResultRow {
        seq: 1,
        suite: "files".to_owned(),
        check_id: "files.a".to_owned(),
        name: "A".to_owned(),
        outcome: "passed".to_owned(),
        duration_ms: 1,
        detail: None,
        tried: None,
        value: None,
        unit: None,
        target: None,
        judged: false,
        source: "app".to_owned(),
    }
}

#[tokio::test]
async fn a_run_left_running_becomes_interrupted_and_keeps_its_results() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let scratch = tempfile::tempdir().expect("scratch");
    vault
        .write_blocking(|tx| {
            insert_run(tx, &run("cut"))?;
            insert_result(tx, "cut", &result())?;
            insert_run(tx, &run("fine"))?;
            tx.execute(
                "UPDATE selftest_runs_no_sync SET state = 'done', ended_at_ms = 20 WHERE run_id = 'fine'",
                haex_crdt::rusqlite::params![],
            )?;
            Ok(())
        })
        .expect("runs");

    let report = at_start(
        &vault,
        scratch.path(),
        &*FakeLevel::at(LogLevel::Standard),
        99,
    )
    .await
    .expect("cleanup");

    assert_eq!(report.runs_interrupted, 1);
    let (cut, fine, kept) = vault
        .read_blocking(|q| {
            Ok((
                read_run(q, "cut")?,
                read_run(q, "fine")?,
                read_results(q, "cut")?,
            ))
        })
        .expect("read");
    let cut = cut.expect("the run stays");
    assert_eq!(
        (cut.state.as_str(), cut.ended_at_ms),
        ("interrupted", Some(99))
    );
    assert_eq!(fine.expect("exists").state, "done");
    assert_eq!(kept.len(), 1);
}

#[tokio::test]
async fn every_scratch_folder_of_an_earlier_run_is_removed_and_the_root_stays() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let scratch = tempfile::tempdir().expect("scratch");
    std::fs::create_dir_all(scratch.path().join("run-a/nested")).expect("dir");
    std::fs::write(scratch.path().join("run-a/nested/big.bin"), [1u8; 64]).expect("file");
    std::fs::write(scratch.path().join("loose.bin"), [1u8; 8]).expect("file");

    let report = at_start(
        &vault,
        scratch.path(),
        &*FakeLevel::at(LogLevel::Standard),
        1,
    )
    .await
    .expect("cleanup");

    assert_eq!(report.scratch_removed, 2);
    assert!(scratch.path().is_dir());
    assert_eq!(std::fs::read_dir(scratch.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_scratch_folder_that_does_not_exist_is_no_error() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let gone = tempfile::tempdir().expect("dir").path().join("never-made");
    let report = at_start(&vault, &gone, &*FakeLevel::at(LogLevel::Standard), 1)
        .await
        .expect("cleanup");
    assert_eq!(report.scratch_removed, 0);
}

#[tokio::test]
async fn the_stored_log_level_is_restored_and_forgotten() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let scratch = tempfile::tempdir().expect("scratch");
    vault
        .write_blocking(|tx| declaration::mark_run_active(tx, "cut", "standard"))
        .expect("mark");
    let level = FakeLevel::at(LogLevel::Verbose);

    let report = at_start(&vault, scratch.path(), &*level, 1)
        .await
        .expect("cleanup");

    assert!(report.level_restored);
    assert_eq!(level.current(), LogLevel::Standard);
    let state = vault
        .read_blocking(|q| declaration::read_state(q))
        .expect("state");
    assert_eq!((state.active_run, state.level_before), (None, None));
}

#[tokio::test]
async fn a_level_that_was_verbose_before_the_run_stays_verbose() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let scratch = tempfile::tempdir().expect("scratch");
    vault
        .write_blocking(|tx| declaration::mark_run_active(tx, "cut", "verbose"))
        .expect("mark");
    let level = FakeLevel::at(LogLevel::Verbose);

    let report = at_start(&vault, scratch.path(), &*level, 1)
        .await
        .expect("cleanup");

    assert!(!report.level_restored);
    assert!(level.sets.lock().unwrap().is_empty());
    let state = vault
        .read_blocking(|q| declaration::read_state(q))
        .expect("state");
    assert_eq!(state.active_run, None, "the mark is forgotten either way");
}

#[tokio::test]
async fn a_vault_without_a_run_changes_nothing() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let scratch = tempfile::tempdir().expect("scratch");
    let level = FakeLevel::at(LogLevel::Standard);

    let report = at_start(&vault, scratch.path(), &*level, 1)
        .await
        .expect("cleanup");

    assert_eq!(
        (
            report.runs_interrupted,
            report.scratch_removed,
            report.level_restored
        ),
        (0, 0, false)
    );
    assert!(level.sets.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_scratch_files_of_a_run_in_another_vault_stay() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let root = tempfile::tempdir().expect("scratch");
    let other = scratch_of(root.path(), "a").join("run-a");
    std::fs::create_dir_all(&other).expect("dir");
    std::fs::write(other.join("big.bin"), [1u8; 8]).expect("file");

    at_start(
        &vault,
        &scratch_of(root.path(), "b"),
        &*FakeLevel::at(LogLevel::Standard),
        1,
    )
    .await
    .expect("cleanup");

    assert!(other.join("big.bin").is_file());
}

#[tokio::test]
async fn the_test_files_of_the_cut_off_run_go_and_those_of_other_runs_stay() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let temp = tempfile::tempdir().expect("temp");
    let cut = uuid::Uuid::new_v4().to_string();
    let own = extension_files::folder(temp.path(), &cut);
    // A run of another instance, which shares the temporary directory.
    let other = extension_files::folder(temp.path(), &uuid::Uuid::new_v4().to_string());
    extension_files::write(&own).expect("own files");
    extension_files::write(&other).expect("other files");

    reclaim_test_files(&vault, temp.path())
        .await
        .expect("nothing was cut off");
    assert!(own.exists());

    vault
        .write_blocking(move |tx| declaration::mark_run_active(tx, &cut, "standard"))
        .expect("mark");
    reclaim_test_files(&vault, temp.path())
        .await
        .expect("reclaimed");

    assert!(!own.exists());
    assert!(other.exists());
}

#[tokio::test]
async fn the_scratch_folder_of_a_run_cut_off_by_an_older_version_goes() {
    let _turn = turn_async().await;
    let (_dir, vault) = vault();
    let root = tempfile::tempdir().expect("scratch");
    let cut = uuid::Uuid::new_v4().to_string();
    let own = root.path().join(&cut);
    let other = root.path().join(uuid::Uuid::new_v4().to_string());
    for folder in [&own, &other] {
        std::fs::create_dir(folder).expect("dir");
        std::fs::write(folder.join("big.bin"), [1u8; 8]).expect("file");
    }

    vault
        .write_blocking(move |tx| declaration::mark_run_active(tx, &cut, "standard"))
        .expect("mark");
    reclaim_old_scratch(&vault, root.path())
        .await
        .expect("reclaimed");

    assert!(!own.exists());
    assert!(
        other.exists(),
        "a run of another process may still write there"
    );
}
