//! Runs against places that refuse, stall, fail or are unreachable, and what the log records.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_place_that_refuses_the_credentials_stops_the_run_at_the_first_file() {
    let (report, asked) = run_against_refusing(FilesErrorCode::Credentials, 30).await;
    assert_eq!(report.outcome, SyncRuleOutcome::Error, "{report:?}");
    assert_eq!(report.counts.errors, 1);
    assert_eq!(asked, 1, "the other files are not asked");
    assert!(report.error.unwrap().contains("stopped after 1"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_that_does_not_answer_makes_the_rule_wait() {
    let (report, asked) = run_against_refusing(FilesErrorCode::Unreachable, 30).await;
    assert_eq!(report.outcome, SyncRuleOutcome::Waiting, "{report:?}");
    assert_eq!(asked, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_that_fail_ten_times_in_a_row_stop_the_run() {
    let (report, asked) = run_against_refusing(FilesErrorCode::NoAccess, 30).await;
    assert_eq!(report.outcome, SyncRuleOutcome::Error, "{report:?}");
    assert_eq!(asked, FAILURES_IN_A_ROW as usize);
    assert_eq!(report.counts.errors, u64::from(FAILURES_IN_A_ROW));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_with_a_file_going_in_needs_no_marker_in_an_object_storage() {
    let w = world(SyncRuleDeleteMode::Keep);
    write(&w.source.join("x.txt"), "x");
    write(&w.source.join("Fotos/2026/y.jpg"), "yy");
    std::fs::create_dir_all(w.source.join("leer")).unwrap();
    let fake = Arc::new(FakeStore::new());
    let storage = StoragePlace::new(Arc::new(StorageFiles::new(fake.clone(), access("b"))), "/");
    let report = w
        .run_with(
            &DevicePlace::with_rule_trash(&w.source),
            &storage,
            &CancellationToken::new(),
        )
        .await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    // Only the empty folder has a marker; the others are the prefixes of their files.
    assert_eq!(
        fake.keys("b"),
        ["Fotos/2026/y.jpg", "leer/", "x.txt"],
        "{:?}",
        fake.calls()
    );
    // A file is checked once, after it went up; the storage is not asked for its name first.
    let calls = fake.calls();
    for key in ["x.txt", "Fotos/2026/y.jpg"] {
        let at = |op: Op| calls.iter().position(|call| *call == (op, key.to_owned()));
        let heads = calls
            .iter()
            .filter(|call| **call == (Op::Head, key.to_owned()))
            .count();
        assert_eq!(heads, 1, "{key}: {calls:?}");
        assert!(at(Op::Put) < at(Op::Head), "{key}: {calls:?}");
    }
    let again = w
        .run_with(
            &DevicePlace::with_rule_trash(&w.source),
            &storage,
            &CancellationToken::new(),
        )
        .await;
    assert_eq!(again.counts.copied, 0, "{again:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_abort_keeps_the_state_of_finished_files_and_leaves_no_half_file() {
    let w = world(SyncRuleDeleteMode::Keep);
    for n in 1..=5 {
        write(&w.source.join(format!("f{n}.txt")), &"x".repeat(n));
    }
    let cancel = CancellationToken::new();
    let source = Tripwire {
        inner: DevicePlace::with_rule_trash(&w.source),
        cancel: cancel.clone(),
        stats: AtomicUsize::new(0),
        after: 3,
        fail_ignore_write: false,
        grows: None,
    };
    let report = w
        .run_with(&source, &DevicePlace::with_rule_trash(&w.target), &cancel)
        .await;
    assert_eq!(report.outcome, SyncRuleOutcome::Cancelled);
    assert_eq!(
        w.state().len(),
        3,
        "only finished files are in the state (FR-015)"
    );
    assert_eq!(names(&w.target).len(), 3, "no half file (FR-014)");
    let again = w.run().await;
    assert_eq!(again.counts.copied, 2, "the rest, nothing twice (SC-005)");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_known_place_that_lists_empty_waits_and_changes_nothing() {
    let w = world(SyncRuleDeleteMode::Mirror);
    let (source, target) = (MemPlace::new(), MemPlace::new());
    source.put("x.txt", b"x", 1);
    let row = StateRow {
        path: "x.txt".to_owned(),
        source: Some(store::Seen {
            size: 1,
            mtime_ms: 1,
        }),
        target: Some(store::Seen {
            size: 1,
            mtime_ms: 2,
        }),
        kept: false,
        hash: None,
    };
    w.db.write_blocking(move |tx| {
        store::put_state(tx, DEVICE, "r1", &row)?;
        Ok(())
    })
    .unwrap();
    let report = w
        .run_with(&source, &target, &CancellationToken::new())
        .await;
    assert_eq!(report.outcome, SyncRuleOutcome::Waiting, "{report:?}");
    assert_eq!(
        target.calls("trash") + target.calls("delete") + target.calls("rename"),
        0
    );
    let gone_source = MemPlace::new();
    target.put("x.txt", b"x", 2);
    let report = w
        .run_with(&gone_source, &target, &CancellationToken::new())
        .await;
    assert_eq!(
        report.outcome,
        SyncRuleOutcome::Waiting,
        "an emptied source never mirrors"
    );
    assert_eq!(target.calls("trash"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_or_unreadable_root_stops_before_any_change() {
    let w = world(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("x.txt"), "x");
    w.run().await;
    let moved = w.source.with_file_name("a-weg");
    std::fs::rename(&w.source, &moved).unwrap();
    let report = w.run().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Waiting, "{report:?}");
    assert_eq!(names(&w.target), ["x.txt"], "nothing deleted (SC-004)");
    std::fs::rename(&moved, &w.source).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&w.source, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root ignores permissions; nothing to check then.
        let readable = std::fs::read_dir(&w.source).is_ok();
        let report = w.run().await;
        std::fs::set_permissions(&w.source, std::fs::Permissions::from_mode(0o755)).unwrap();
        if !readable {
            assert!(
                matches!(
                    report.outcome,
                    SyncRuleOutcome::Waiting | SyncRuleOutcome::Error
                ),
                "{report:?}"
            );
            assert_eq!(names(&w.target), ["x.txt"]);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_is_logged_with_its_files_and_a_waiting_run_with_its_reason() {
    use crate::file_sync::run_log::{SyncRuleRunAction, SyncRuleTrashKind};
    let w = world(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("x.txt"), "x");
    write(&w.source.join("bleibt.txt"), "b");
    w.run().await;
    std::fs::remove_file(w.source.join("x.txt")).unwrap();
    w.run().await;
    let moved = w.source.with_file_name("a-weg");
    std::fs::rename(&w.source, &moved).unwrap();
    w.run().await;
    let runs =
        w.db.read_blocking(|r| Ok(run_log::runs(r, DEVICE, "r1")))
            .unwrap()
            .unwrap();
    assert_eq!(runs.len(), 3);
    assert_eq!(
        runs[0].outcome,
        SyncRuleOutcome::Waiting,
        "the latest first"
    );
    assert!(runs[0].error.is_some(), "with its reason (FR-043)");
    assert_eq!(runs[2].copied, 2);
    let items = |run: &str| {
        let run = run.to_owned();
        w.db.read_blocking(move |r| Ok(run_log::items(r, DEVICE, &run, 0, 100)))
            .unwrap()
            .unwrap()
    };
    let first = items(&runs[2].id);
    assert_eq!(
        first
            .iter()
            .map(|item| (item.action, item.path.as_str()))
            .collect::<Vec<_>>(),
        [
            (SyncRuleRunAction::Copy, "bleibt.txt"),
            (SyncRuleRunAction::Copy, "x.txt")
        ]
    );
    let deleted = items(&runs[1].id);
    assert_eq!(deleted[0].action, SyncRuleRunAction::Delete);
    assert_eq!(deleted[0].trash_kind, Some(SyncRuleTrashKind::Rule));
    assert_eq!(
        deleted[0].trash_path.as_deref(),
        Some(".haex-trash/run1/x.txt")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_exclusion_added_later_leaves_the_file_alone_until_it_goes() {
    let w = both(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("x.tmp"), "eins");
    write(&w.source.join("bleibt.txt"), "b");
    w.run().await;
    write(&w.source.join(".haex-ignore"), "*.tmp\n[z-a\n");
    std::fs::remove_file(w.target.join("x.tmp")).unwrap();
    let report = w.run().await;
    assert_eq!(
        report.outcome,
        SyncRuleOutcome::Done,
        "a bad line does not stop it"
    );
    assert_eq!(report.ignore_errors.len(), 1, "and is named (FR-038)");
    assert!(w.source.join("x.tmp").is_file(), "not mirrored (SC-009)");
    assert!(!w.target.join("x.tmp").exists(), "not copied back");
    assert!(
        w.state().iter().all(|row| row.path != "x.tmp"),
        "out of the state (FR-040)"
    );
    // The emptied file reaches B first; the union holds until then.
    write(&w.source.join(".haex-ignore"), "");
    w.run().await;
    w.run().await;
    assert_eq!(
        read(&w.target.join("x.tmp")),
        "eins",
        "new again once the exclusion goes"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_place_waits() {
    let w = world(SyncRuleDeleteMode::Keep);
    let (source, target) = (MemPlace::new(), MemPlace::new());
    target.set_unreachable(true);
    let report = w
        .run_with(&source, &target, &CancellationToken::new())
        .await;
    assert_eq!(report.outcome, SyncRuleOutcome::Waiting);
}
