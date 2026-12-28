//! Runs of rules whose source is a single file, including invalid sources.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_file_rule_copies_its_file_and_nothing_else_and_then_nothing_at_all() {
    let w = file_world();
    let first = w.run_file().await;
    assert_eq!(first.outcome, SyncRuleOutcome::Done, "{first:?}");
    assert_eq!(first.counts.copied, 1);
    assert_eq!(
        names(&w.target),
        [FILE],
        "only the file, not its neighbours"
    );
    assert_eq!(
        std::fs::read_to_string(w.target.join(FILE)).unwrap(),
        "eins"
    );
    let second = w.run_file().await;
    assert_eq!(second.outcome, SyncRuleOutcome::Done);
    assert_eq!(
        second.counts.copied, 0,
        "an unchanged source copies nothing"
    );
    assert_eq!(second.items.len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_source_file_is_copied_again_and_the_log_has_the_copy() {
    let w = file_world();
    assert_eq!(w.run_file().await.counts.copied, 1);
    write(&w.source.join(FILE), "zwei und drei");
    let report = w.run_file().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!(report.counts.copied, 1);
    assert_eq!(
        std::fs::read_to_string(w.target.join(FILE)).unwrap(),
        "zwei und drei"
    );
    assert!(
        report
            .items
            .iter()
            .any(|item| item.path == FILE && item.action == run_log::SyncRuleRunAction::Copy),
        "{:?}",
        report.items
    );
    assert_eq!(names(&w.target), [FILE]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_different_file_at_the_target_on_the_first_run_is_kept_as_a_conflict_copy() {
    let w = file_world();
    write(&w.target.join(FILE), "fremde Version");
    let report = w.run_file().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!(report.conflict_copies.len(), 1, "{report:?}");
    assert_eq!(
        std::fs::read_to_string(w.target.join(FILE)).unwrap(),
        "eins"
    );
    let all = names(&w.target);
    assert_eq!(all.len(), 2, "the file and the conflict copy: {all:?}");
    let aside = all.iter().find(|name| name.as_str() != FILE).unwrap();
    assert_eq!(
        std::fs::read_to_string(w.target.join(aside)).unwrap(),
        "fremde Version",
        "nothing is lost"
    );
    let mut later = w.run_file().await;
    crate::file_sync::status::carry_conflicts(Some(&report), &mut later);
    assert_eq!(later.conflict_copies, report.conflict_copies);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_copy_of_a_one_way_file_rule_stays_and_counts_a_deviation() {
    let w = file_world();
    assert_eq!(w.run_file().await.counts.copied, 1);
    write(&w.target.join(FILE), "im Ziel geändert");
    let report = w.run_file().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!(report.counts.deviations, 1);
    assert_eq!(report.counts.copied, 0);
    assert_eq!(
        std::fs::read_to_string(w.target.join(FILE)).unwrap(),
        "im Ziel geändert"
    );
    // The source changes later too: the changed copy is kept as a conflict copy, the source wins.
    write(&w.source.join(FILE), "Quelle neu und länger");
    let again = w.run_file().await;
    assert_eq!(again.conflict_copies.len(), 1, "{again:?}");
    assert_eq!(
        std::fs::read_to_string(w.target.join(FILE)).unwrap(),
        "Quelle neu und länger"
    );
    assert!(names(&w.target).iter().any(|name| name != FILE
        && std::fs::read_to_string(w.target.join(name)).unwrap() == "im Ziel geändert"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_renamed_moved_or_deleted_source_file_leaves_the_target_untouched_and_the_source_invalid()
{
    for both in [false, true] {
        for action in ["rename", "move", "delete"] {
            let mut w = file_world();
            if both {
                w.rule.direction = Direction::Both;
            }
            assert_eq!(w.run_file().await.counts.copied, 1);
            let file = w.source.join(FILE);
            match action {
                "rename" => std::fs::rename(&file, w.source.join("Haushalt-2026.ods")).unwrap(),
                "move" => {
                    std::fs::create_dir(w.source.join("alt")).unwrap();
                    std::fs::rename(&file, w.source.join("alt").join(FILE)).unwrap();
                }
                _ => std::fs::remove_file(&file).unwrap(),
            }
            // Twice: the second run finds the same, and still changes nothing.
            invalid_run(&w, "noFile").await;
            invalid_run(&w, "noFile").await;
            both_still_there(&w, "eins");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_above_the_source_file_renamed_or_a_folder_at_its_path_is_invalid() {
    let mut w = file_world();
    let sub = w.source.join("sub");
    write(&sub.join(FILE), "eins");
    w.rule.source.path = sub.join(FILE).to_string_lossy().into_owned();
    assert_eq!(w.run_file().await.counts.copied, 1);
    std::fs::rename(&sub, w.source.join("sub2")).unwrap();
    invalid_run(&w, "folderGone").await;
    both_still_there(&w, "eins");

    // A folder at the file's path, in a folder that is there.
    let mut w = file_world();
    assert_eq!(w.run_file().await.counts.copied, 1);
    std::fs::remove_file(w.source.join(FILE)).unwrap();
    std::fs::create_dir(w.source.join(FILE)).unwrap();
    invalid_run(&w, "noFile").await;
    both_still_there(&w, "eins");
    w.rule.direction = Direction::Both;
    invalid_run(&w, "noFile").await;
    both_still_there(&w, "eins");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_at_the_path_again_ends_the_invalid_state_without_a_step_by_the_user() {
    let w = file_world();
    assert_eq!(w.run_file().await.counts.copied, 1);
    std::fs::remove_file(w.source.join(FILE)).unwrap();
    invalid_run(&w, "noFile").await;
    write(&w.source.join(FILE), "wieder da, anders");
    let report = w.run_file().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!(report.counts.copied, 1);
    assert_eq!(
        std::fs::read_to_string(w.target.join(FILE)).unwrap(),
        "wieder da, anders"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_replaced_by_renaming_a_new_one_over_it_stays_valid() {
    let w = file_world();
    assert_eq!(w.run_file().await.counts.copied, 1);
    // An editor that writes a new file beside the old one and renames it over the old one.
    write(&w.source.join("Haushalt.ods.tmp"), "neu geschrieben");
    std::fs::rename(w.source.join("Haushalt.ods.tmp"), w.source.join(FILE)).unwrap();
    let report = w.run_file().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!(
        std::fs::read_to_string(w.target.join(FILE)).unwrap(),
        "neu geschrieben"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_edited_to_the_renamed_file_is_valid_and_runs() {
    let mut w = file_world();
    assert_eq!(w.run_file().await.counts.copied, 1);
    std::fs::rename(w.source.join(FILE), w.source.join("Haushalt-2026.ods")).unwrap();
    invalid_run(&w, "noFile").await;
    // The edit picks the renamed file as the source.
    w.rule.source.path = w
        .source
        .join("Haushalt-2026.ods")
        .to_string_lossy()
        .into_owned();
    let report = w.run_file().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Done, "{report:?}");
    assert_eq!(report.counts.copied, 1);
    assert_eq!(
        names(&w.target),
        ["Haushalt-2026.ods", FILE],
        "the old copy stays, nothing is deleted"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_rule_with_an_invalid_source_changes_neither_file() {
    let w = file_world();
    assert_eq!(w.run_file().await.counts.copied, 1);
    std::fs::remove_file(w.source.join(FILE)).unwrap();
    invalid_run(&w, "noFile").await;
    let gone =
        w.db.write_blocking(|tx| Ok(store::delete_rule(tx, DEVICE, "r1")))
            .unwrap()
            .unwrap();
    assert!(gone);
    both_still_there(&w, "eins");
    assert!(!w.source.join(FILE).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_target_folder_waits_and_deletes_nothing() {
    let w = file_world();
    assert_eq!(w.run_file().await.counts.copied, 1);
    std::fs::remove_dir_all(&w.target).unwrap();
    let report = w.run_file().await;
    assert_eq!(report.outcome, SyncRuleOutcome::Waiting, "{report:?}");
    assert!(
        report
            .error
            .as_deref()
            .is_some_and(|e| e.starts_with("target")),
        "{report:?}"
    );
    assert_eq!(
        std::fs::read_to_string(w.source.join(FILE)).unwrap(),
        "eins",
        "the source is untouched"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_source_place_waits_and_is_not_an_invalid_source() {
    let w = file_world();
    let memory = MemPlace::new();
    memory.set_unreachable(true);
    let source = OneFilePlace::new(Box::new(memory), FILE);
    let (_, target) = w.file_places();
    let report = w
        .run_with(&source, &target, &CancellationToken::new())
        .await;
    assert_eq!(report.outcome, SyncRuleOutcome::Waiting, "{report:?}");
    assert!(
        report
            .error
            .as_deref()
            .is_some_and(|e| e.starts_with("source")),
        "{report:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_two_way_file_rule_brings_an_edited_copy_back_and_keeps_both_versions_in_a_conflict() {
    let mut w = file_world();
    w.rule.direction = Direction::Both;
    assert_eq!(w.run_file().await.counts.copied, 1);
    // Only the copy changed: it goes back to the source.
    write(&w.target.join(FILE), "im Ziel bearbeitet");
    let back = w.run_file().await;
    assert_eq!(back.outcome, SyncRuleOutcome::Done, "{back:?}");
    assert_eq!(back.counts.copied, 1);
    assert_eq!(
        std::fs::read_to_string(w.source.join(FILE)).unwrap(),
        "im Ziel bearbeitet"
    );
    // Both changed since the last run: neither is overwritten, both versions are on both sides.
    write(&w.source.join(FILE), "links geändert!");
    write(&w.target.join(FILE), "rechts geändert");
    let conflict = w.run_file().await;
    assert_eq!(conflict.outcome, SyncRuleOutcome::Done, "{conflict:?}");
    assert_eq!(conflict.counts.conflicts, 1);
    for folder in [&w.source, &w.target] {
        let mut versions: Vec<String> = names(folder)
            .into_iter()
            .filter(|name| name.starts_with("Haushalt"))
            .map(|name| std::fs::read_to_string(folder.join(name)).unwrap())
            .collect();
        versions.sort();
        assert_eq!(
            versions,
            ["links geändert!", "rechts geändert"],
            "{folder:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_copy_is_copied_again_and_nothing_is_deleted_whatever_the_mode() {
    for both in [false, true] {
        for mode in [
            SyncRuleDeleteMode::Keep,
            SyncRuleDeleteMode::Mirror,
            SyncRuleDeleteMode::Ask,
        ] {
            let mut w = file_world();
            w.rule.delete_mode = mode;
            if both {
                w.rule.direction = Direction::Both;
            }
            assert_eq!(w.run_file().await.counts.copied, 1);
            std::fs::remove_file(w.target.join(FILE)).unwrap();
            let report = w.run_file().await;
            assert_eq!(
                report.outcome,
                SyncRuleOutcome::Done,
                "both={both} {mode:?}: {report:?}"
            );
            assert_eq!(report.counts.copied, 1);
            assert_eq!(report.counts.deleted, 0);
            assert_eq!(report.counts.pending, 0);
            both_still_there(&w, "eins");
            assert_eq!(
                std::fs::read_to_string(w.source.join(FILE)).unwrap(),
                "eins",
                "the source is never deleted"
            );
        }
    }
}
