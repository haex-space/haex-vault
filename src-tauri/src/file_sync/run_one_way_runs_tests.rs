//! Runs of a one-way rule between two real folders.

use super::*;
use crate::remote_storage::StorageError;

#[tokio::test(flavor = "multi_thread")]
async fn the_first_run_copies_everything_and_the_second_nothing() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("x.txt"), "x");
    write(&w.source.join("Fotos/2026/y.jpg"), "yy");
    std::fs::create_dir_all(w.source.join("leer")).unwrap();
    let first = w.run().await;
    assert_eq!(first.outcome, SyncRuleOutcome::Done, "{first:?}");
    assert_eq!(first.counts.copied, 2);
    assert_eq!(names(&w.target), ["Fotos/2026/y.jpg", "x.txt"]);
    assert!(w.target.join("leer").is_dir(), "empty folders come too");
    let second = w.run().await;
    assert_eq!(second.outcome, SyncRuleOutcome::Done);
    assert_eq!(second.counts.copied, 0);
    let rule =
        w.db.read_blocking(|r| Ok(store::rule(r, DEVICE, "r1")))
            .unwrap()
            .unwrap()
            .unwrap();
    assert_eq!(rule.last_outcome, Some(SyncRuleOutcome::Done));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_reports_its_phases_and_the_copied_files() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("x.txt"), "abc");
    write(&w.source.join("Fotos/y.jpg"), "de");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let reporter = Reporter::new("r1", move |progress| {
        sink.lock().unwrap().push(progress.clone());
    });
    let report = w
        .run_reporting(
            &DevicePlace::with_rule_trash(&w.source),
            &DevicePlace::with_rule_trash(&w.target),
            &CancellationToken::new(),
            &reporter,
        )
        .await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].phase, SyncRulePhase::Scanning);
    let planned = seen
        .iter()
        .find(|progress| progress.phase == SyncRulePhase::Copying)
        .unwrap();
    assert_eq!((planned.files_total, planned.bytes_total), (2, 5));
    let last = seen.last().unwrap();
    assert_eq!(
        (last.files_done, last.bytes_done),
        (2, 5),
        "the last report is the finished copy"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_state_holds_the_targets_measured_time_and_the_hash() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("x.txt"), "abc");
    w.run().await;
    let row = w.state().pop().unwrap();
    let target = DevicePlace::with_rule_trash(&w.target)
        .stat("x.txt")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.target.unwrap().mtime_ms, target.mtime_ms);
    assert_eq!(
        row.hash.as_deref(),
        Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_file_arrives_and_a_deleted_one_stays_with_keep() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("x.txt"), "1");
    write(&w.source.join("y.txt"), "1");
    w.run().await;
    write(&w.source.join("x.txt"), "zwei");
    std::fs::remove_file(w.source.join("y.txt")).unwrap();
    let report = w.run().await;
    assert_eq!(report.counts.copied, 1);
    assert_eq!(report.counts.kept, 1);
    assert_eq!(
        std::fs::read_to_string(w.target.join("x.txt")).unwrap(),
        "zwei"
    );
    assert!(w.target.join("y.txt").exists(), "keep leaves it (FR-020)");
    let again = w.run().await;
    assert_eq!(
        again.counts.copied + again.counts.kept,
        0,
        "and never again"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn mirror_moves_a_deleted_file_into_the_rule_trash() {
    let w = world(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("x.txt"), "1");
    write(&w.source.join("keep.txt"), "1");
    w.run().await;
    std::fs::remove_file(w.source.join("x.txt")).unwrap();
    let report = w.run().await;
    assert_eq!(report.counts.deleted, 1);
    assert_eq!(
        report.trashed[0].to,
        Trashed::Rule(".haex-trash/run1/x.txt".to_owned())
    );
    assert!(w.target.join(".haex-trash/run1/x.txt").is_file());
    assert!(!w.target.join("x.txt").exists());
    assert_eq!(w.run().await.counts.copied, 0, "the trash is not synced");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_at_the_target_is_reported_and_kept() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("x.txt"), "1");
    w.run().await;
    write(&w.target.join("x.txt"), "von Hand");
    let report = w.run().await;
    assert_eq!(report.counts.deviations, 1);
    assert_eq!(
        std::fs::read_to_string(w.target.join("x.txt")).unwrap(),
        "von Hand"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_meeting_adopts_equal_files_and_keeps_both_of_different_ones() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("same.txt"), "gleich");
    write(&w.target.join("same.txt"), "gleich");
    write(&w.source.join("other.txt"), "AAAA");
    write(&w.target.join("other.txt"), "BBBB");
    let report = w.run().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!(report.counts.adopted, 1);
    assert_eq!(report.counts.copied, 1);
    assert_eq!(report.counts.conflicts, 1);
    assert_eq!(
        std::fs::read_to_string(w.target.join("other.txt")).unwrap(),
        "AAAA"
    );
    assert_eq!(
        std::fs::read_to_string(w.target.join("other (Konflikt Laptop 2026-10-27).txt")).unwrap(),
        "BBBB",
        "nothing is lost (FR-012a)"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conflict_whose_aside_fails_leaves_the_storage_version_alone() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("other.txt"), "AAAA");
    let fake = Arc::new(FakeStore::new());
    fake.insert("b", "other.txt", b"BB");
    // A storage renames by copying: the version at the target cannot be set aside.
    fake.fail(Op::Copy, StorageError::MissingRight);
    let storage = StoragePlace::new(Arc::new(StorageFiles::new(fake.clone(), access("b"))), "/");
    let report = w
        .run_with(
            &DevicePlace::with_rule_trash(&w.source),
            &storage,
            &CancellationToken::new(),
        )
        .await;
    assert_eq!(report.outcome, SyncRuleOutcome::Partial, "{report:?}");
    assert_eq!(report.counts.copied, 0, "the copy waits for the aside");
    assert_eq!(
        fake.object("b", "other.txt").as_deref(),
        Some(b"BB".as_slice()),
        "the target's version is not replaced while it has no copy (FR-012): {:?}",
        fake.calls()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_file_is_moved_at_the_target_without_copying() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("alt/x.txt"), "inhalt");
    w.run().await;
    std::fs::create_dir_all(w.source.join("neu")).unwrap();
    std::fs::rename(w.source.join("alt/x.txt"), w.source.join("neu/x.txt")).unwrap();
    let report = w.run().await;
    assert_eq!(report.counts.moved, 1, "{report:?}");
    assert_eq!(report.counts.copied, 0);
    assert!(w.target.join("neu/x.txt").is_file());
    assert!(!w.target.join("alt/x.txt").exists());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn links_are_skipped_and_named() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("x.txt"), "x");
    std::os::unix::fs::symlink(w.source.join("x.txt"), w.source.join("link")).unwrap();
    let report = w.run().await;
    assert_eq!(report.skipped, [("link".to_owned(), SkipReason::Link)]);
    assert_eq!(names(&w.target), ["x.txt"]);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_failing_file_does_not_stop_the_run_and_comes_again() {
    use std::os::unix::fs::PermissionsExt;
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("good.txt"), "g");
    write(&w.source.join("locked.txt"), "l");
    std::fs::set_permissions(
        w.source.join("locked.txt"),
        std::fs::Permissions::from_mode(0o000),
    )
    .unwrap();
    if std::fs::read(w.source.join("locked.txt")).is_ok() {
        return; // root ignores permissions
    }
    let report = w.run().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Partial);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].0, "locked.txt");
    assert!(w.target.join("good.txt").exists());
    std::fs::set_permissions(
        w.source.join("locked.txt"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let again = w.run().await;
    assert_eq!(again.outcome, SyncRuleOutcome::Done);
    assert!(w.target.join("locked.txt").exists(), "tried again (FR-023)");
}

/// Runs while `file` of the source is written to during its copy.
async fn run_while_growing(w: &World, file: &str) -> RunReport {
    let cancel = CancellationToken::new();
    let source = Tripwire {
        inner: DevicePlace::with_rule_trash(&w.source),
        cancel: cancel.clone(),
        stats: AtomicUsize::new(0),
        after: usize::MAX,
        fail_ignore_write: false,
        grows: Some(w.source.join(file)),
    };
    let target = DevicePlace::with_rule_trash(&w.target);
    w.run_with(&source, &target, &cancel).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_file_that_changes_during_its_copy_leaves_no_copy() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("log.txt"), "eins");
    let first = run_while_growing(&w, "log.txt").await;
    assert_eq!(first.counts.errors, 1, "{first:?}");
    assert!(names(&w.target).is_empty());
    let second = w.run().await;
    assert_eq!((second.counts.copied, second.counts.conflicts), (1, 0));
    assert_eq!(names(&w.target), ["log.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_file_that_changes_during_its_copy_is_copied_again() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("log.txt"), "eins");
    w.run().await;
    write(&w.source.join("log.txt"), "zwei!");
    let during = run_while_growing(&w, "log.txt").await;
    assert_eq!(during.counts.errors, 1, "{during:?}");
    let after = w.run().await;
    assert_eq!((after.counts.copied, after.counts.conflicts), (1, 0));
    assert_eq!(names(&w.target), ["log.txt"]);
    assert_eq!(
        read(&w.target.join("log.txt")),
        read(&w.source.join("log.txt"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mirrored_file_that_became_a_folder_is_replaced_by_it() {
    let w = world(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("x"), "file");
    w.run().await;
    std::fs::remove_file(w.source.join("x")).unwrap();
    for n in 0..FAILURES_IN_A_ROW + 2 {
        write(&w.source.join(format!("x/{n}.txt")), "in");
    }
    let report = w.run().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!((report.counts.deleted, report.counts.conflicts), (1, 0));
    assert!(w.target.join("x/0.txt").is_file());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_does_not_work_everywhere_is_reported_and_stops_and_deletes_nothing() {
    let w = world(SyncRuleDeleteMode::Mirror);
    for n in 0..=FAILURES_IN_A_ROW {
        write(&w.source.join(format!("NUL.{n}")), "x");
    }
    write(&w.source.join("z.txt"), "z");
    for _ in 0..2 {
        let report = w.run().await;
        assert_eq!(report.counts.errors, u64::from(FAILURES_IN_A_ROW) + 1);
        assert_eq!(report.counts.deleted, 0);
        assert_eq!(names(&w.target), ["z.txt"]);
        assert_eq!(names(&w.source).len(), FAILURES_IN_A_ROW as usize + 2);
    }
}
