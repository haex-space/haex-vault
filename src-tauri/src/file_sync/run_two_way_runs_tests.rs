//! Runs of a two-way rule between two real folders.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn two_way_new_and_changed_files_reach_both_sides() {
    let w = both(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("x.txt"), "x");
    write(&w.target.join("Fotos/y.txt"), "y");
    let first = w.run().await;
    assert_eq!(first.outcome, SyncRuleOutcome::Done, "{first:?}");
    assert_eq!(names(&w.source), ["Fotos/y.txt", "x.txt"]);
    assert_eq!(names(&w.target), ["Fotos/y.txt", "x.txt"]);
    write(&w.target.join("Fotos/y.txt"), "geändert");
    let second = w.run().await;
    assert_eq!(second.counts.copied, 1, "{second:?}");
    assert_eq!(read(&w.source.join("Fotos/y.txt")), "geändert");
    assert_eq!(w.run().await.counts.copied, 0, "and then nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_way_both_changed_the_newer_keeps_the_name_and_both_sides_get_both() {
    let w = both(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("x.txt"), "1");
    w.run().await;
    write_at(&w.source.join("x.txt"), "älter", 1_700_000_000);
    write_at(&w.target.join("x.txt"), "neuer!", 1_700_000_100);
    let report = w.run().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!(report.counts.conflicts, 1);
    let aside = "x (Konflikt Laptop 2026-10-27).txt";
    assert_eq!(report.conflict_copies, [aside]);
    for side in [&w.source, &w.target] {
        assert_eq!(names(side), [aside, "x.txt"]);
        assert_eq!(read(&side.join("x.txt")), "neuer!");
        assert_eq!(read(&side.join(aside)), "älter");
    }
    let again = w.run().await;
    assert_eq!(again.counts.copied + again.counts.conflicts, 0, "{again:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_way_a_deleted_file_changed_on_the_other_side_comes_back() {
    let w = both(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("x.txt"), "1");
    // A place that lists empty would make the rule wait (FR-022).
    write(&w.source.join("bleibt.txt"), "1");
    w.run().await;
    std::fs::remove_file(w.source.join("x.txt")).unwrap();
    write(&w.target.join("x.txt"), "geändert");
    let report = w.run().await;
    assert_eq!(report.counts.deleted, 0, "{report:?}");
    assert_eq!(read(&w.source.join("x.txt")), "geändert", "FR-013");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_way_a_deletion_is_mirrored_into_the_trash_of_the_other_side() {
    let w = both(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("x.txt"), "1");
    write(&w.source.join("bleibt.txt"), "1");
    w.run().await;
    std::fs::remove_file(w.target.join("x.txt")).unwrap();
    let report = w.run().await;
    assert_eq!(report.counts.deleted, 1, "{report:?}");
    assert!(w.source.join(".haex-trash/run1/x.txt").is_file());
    assert_eq!(names(&w.target), ["bleibt.txt"]);
    let again = w.run().await;
    assert_eq!(again.counts.copied, 0, "the rule trash is never synced");
    assert_eq!(names(&w.target), ["bleibt.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_deletion_goes_when_the_file_comes_back() {
    let w = both(SyncRuleDeleteMode::Ask);
    write(&w.source.join("x.txt"), "1");
    write(&w.source.join("bleibt.txt"), "1");
    w.run().await;
    std::fs::remove_file(w.source.join("x.txt")).unwrap();
    let report = w.run().await;
    assert_eq!(report.counts.pending, 1, "{report:?}");
    write_at(&w.source.join("x.txt"), "wieder da", 1_800_000_000);
    w.run().await;
    let pending =
        w.db.read_blocking(|r| Ok(store::pending(r, DEVICE, "r1")))
            .unwrap()
            .unwrap();
    assert!(pending.is_empty(), "{pending:?}");
    assert_eq!(read(&w.target.join("x.txt")), "wieder da");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_way_a_file_moved_on_the_other_side_moves_here() {
    let w = both(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("alt/x.txt"), "inhalt");
    w.run().await;
    std::fs::create_dir_all(w.target.join("neu")).unwrap();
    std::fs::rename(w.target.join("alt/x.txt"), w.target.join("neu/x.txt")).unwrap();
    let report = w.run().await;
    assert_eq!(report.counts.moved, 1, "{report:?}");
    assert_eq!(report.counts.copied, 0);
    assert_eq!(names(&w.source), ["neu/x.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_way_a_first_run_adopts_equal_files_and_keeps_both_of_different_ones() {
    let w = both(SyncRuleDeleteMode::Mirror);
    write(&w.source.join("same.txt"), "gleich");
    write(&w.target.join("same.txt"), "gleich");
    write_at(&w.source.join("other.txt"), "AAAA", 1_700_000_000);
    write_at(&w.target.join("other.txt"), "BBBB", 1_700_000_100);
    let report = w.run().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!(report.counts.adopted, 1);
    assert_eq!(report.counts.conflicts, 1);
    for side in [&w.source, &w.target] {
        assert_eq!(read(&side.join("other.txt")), "BBBB");
        assert_eq!(
            read(&side.join("other (Konflikt Laptop 2026-10-27).txt")),
            "AAAA"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_way_differing_exclusion_files_keep_both_and_become_their_union() {
    use crate::file_sync::run_log::SyncRuleRunAction;

    let w = both(SyncRuleDeleteMode::Mirror);
    write(&w.source.join(".haex-ignore"), "*.tmp\n");
    write(&w.target.join(".haex-ignore"), "*.log\n");
    write(&w.source.join("x.tmp"), "a");
    write(&w.target.join("y.log"), "b");
    let (aside_source, aside_target) = (
        ".haex-ignore (Konflikt Laptop 2026-10-27)",
        ".haex-ignore (Konflikt Laptop 2026-10-27 2)",
    );
    let report = w.run().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    let runs =
        w.db.read_blocking(|r| Ok(run_log::runs(r, DEVICE, "r1")))
            .unwrap()
            .unwrap();
    let items =
        w.db.read_blocking({
            let run_id = runs[0].id.clone();
            move |r| Ok(run_log::items(r, DEVICE, &run_id, 0, 100))
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        items
            .iter()
            .map(|item| (item.action, item.path.as_str(), item.side))
            .collect::<Vec<_>>(),
        [
            (
                SyncRuleRunAction::ConflictCopy,
                ".haex-ignore",
                SyncRuleSide::Source
            ),
            (
                SyncRuleRunAction::ConflictCopy,
                ".haex-ignore",
                SyncRuleSide::Target
            ),
            (SyncRuleRunAction::Copy, aside_source, SyncRuleSide::Target),
            (SyncRuleRunAction::Copy, aside_target, SyncRuleSide::Source),
            (
                SyncRuleRunAction::Copy,
                ".haex-ignore",
                SyncRuleSide::Source
            ),
            (
                SyncRuleRunAction::Copy,
                ".haex-ignore",
                SyncRuleSide::Target
            ),
        ]
    );
    for side in [&w.source, &w.target] {
        assert_eq!(read(&side.join(".haex-ignore")), "*.tmp\n*.log\n");
        assert_eq!(read(&side.join(aside_source)), "*.tmp\n");
        assert_eq!(read(&side.join(aside_target)), "*.log\n");
    }
    assert!(!w.target.join("x.tmp").exists() && !w.source.join("y.log").exists());
    let again = w.run().await;
    assert_eq!(again.counts.copied + again.counts.conflicts, 0, "{again:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_exclusion_union_write_keeps_both_original_files() {
    let w = both(SyncRuleDeleteMode::Mirror);
    write(&w.source.join(".haex-ignore"), "*.tmp\n");
    write(&w.target.join(".haex-ignore"), "*.log\n");
    let source = Tripwire {
        inner: DevicePlace::with_rule_trash(&w.source),
        cancel: CancellationToken::new(),
        stats: AtomicUsize::new(0),
        after: usize::MAX,
        fail_ignore_write: true,
        grows: None,
    };

    let report = w
        .run_with(
            &source,
            &DevicePlace::with_rule_trash(&w.target),
            &CancellationToken::new(),
        )
        .await;

    assert_eq!(report.outcome, SyncRuleOutcome::Partial, "{report:?}");
    assert_eq!(
        report.conflict_copies,
        [
            ".haex-ignore (Konflikt Laptop 2026-10-27)",
            ".haex-ignore (Konflikt Laptop 2026-10-27 2)"
        ]
    );
    assert_eq!(read(&w.source.join(".haex-ignore")), "*.tmp\n");
    assert_eq!(read(&w.target.join(".haex-ignore")), "*.log\n");
}
