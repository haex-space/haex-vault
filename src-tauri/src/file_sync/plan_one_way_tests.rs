//! The plan of a one-way rule: copies, conflicts, deletions, moves and exclusions.

use super::*;

#[test]
fn a_new_file_is_copied() {
    let plan = Case::new(listing(&[("x", 1, 1)]), listing(&[]), vec![]).plan();
    assert_eq!(plan.steps, [copy("x", false)]);
}

#[test]
fn a_changed_file_replaces_the_unchanged_target() {
    let plan = Case::new(
        listing(&[("x", 2, 5)]),
        listing(&[("x", 1, 9)]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .plan();
    assert_eq!(plan.steps, [copy("x", true)]);
}

#[test]
fn an_unchanged_file_does_nothing() {
    let plan = Case::new(
        listing(&[("x", 1, 1)]),
        listing(&[("x", 1, 9)]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .plan();
    assert!(plan.steps.is_empty());
}

#[test]
fn a_change_at_the_target_is_reported_never_overwritten() {
    let plan = Case::new(
        listing(&[("x", 1, 1)]),
        listing(&[("x", 3, 20)]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .plan();
    assert_eq!(plan.steps, [report("x", Deviation::Changed)]);
    let deleted = Case::new(
        listing(&[("x", 1, 1)]),
        listing(&[]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .plan();
    assert_eq!(deleted.steps, [report("x", Deviation::Deleted)]);
}

#[test]
fn a_file_only_at_the_target_is_reported_once() {
    let first = Case::new(listing(&[]), listing(&[("mine", 1, 1)]), vec![]).plan();
    assert_eq!(first.steps, [report("mine", Deviation::Added)]);
    let later = Case::new(
        listing(&[]),
        listing(&[("mine", 1, 1)]),
        vec![row("mine", None, seen(1, 1))],
    )
    .plan();
    assert!(later.steps.is_empty(), "known since the last run");
}

#[test]
fn changed_on_both_sides_the_target_version_goes_aside() {
    let plan = Case::new(
        listing(&[("x", 2, 5)]),
        listing(&[("x", 3, 20)]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .plan();
    assert_eq!(
        plan.steps,
        [
            Step::Aside {
                side: SyncRuleSide::Target,
                path: "x".to_owned(),
                to: "x.conflict".to_owned(),
            },
            copy("x", false),
        ]
    );
}

#[test]
fn deleted_at_the_source_follows_the_delete_mode() {
    let case = |mode| {
        Case::new(
            listing(&[]),
            listing(&[("x", 1, 9)]),
            vec![row("x", seen(1, 1), seen(1, 9))],
        )
        .mode(mode)
        .plan()
        .steps
    };
    assert_eq!(
        case(SyncRuleDeleteMode::Keep),
        [Step::Keep {
            path: "x".to_owned()
        }]
    );
    assert_eq!(
        case(SyncRuleDeleteMode::Mirror),
        [Step::Delete {
            side: SyncRuleSide::Target,
            path: "x".to_owned()
        }]
    );
    assert_eq!(
        case(SyncRuleDeleteMode::Ask),
        [Step::Pending {
            side: SyncRuleSide::Target,
            path: "x".to_owned()
        }]
    );
}

#[test]
fn a_kept_file_is_not_copied_back_or_deleted() {
    let mut kept = row("x", seen(1, 1), seen(1, 9));
    kept.kept = true;
    let plan = Case::new(listing(&[]), listing(&[("x", 1, 9)]), vec![kept])
        .mode(SyncRuleDeleteMode::Mirror)
        .plan();
    assert!(plan.steps.is_empty());
}

#[test]
fn deleted_at_the_source_and_changed_at_the_target_stays() {
    let plan = Case::new(
        listing(&[]),
        listing(&[("x", 5, 30)]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .mode(SyncRuleDeleteMode::Mirror)
    .plan();
    assert_eq!(plan.steps, [report("x", Deviation::Changed)]);
}

#[test]
fn gone_on_both_sides_the_state_goes() {
    let plan = Case::new(
        listing(&[]),
        listing(&[]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .plan();
    assert_eq!(
        plan.steps,
        [Step::Forget {
            path: "x".to_owned()
        }]
    );
}

#[test]
fn a_first_meeting_adopts_equal_files_and_asks_for_hashes_before() {
    let case = Case::new(listing(&[("x", 4, 1)]), listing(&[("x", 4, 9)]), vec![]);
    let first = case.plan();
    assert!(first.steps.is_empty());
    assert_eq!(
        first.hash_reads,
        [
            (SyncRuleSide::Source, "x".to_owned()),
            (SyncRuleSide::Target, "x".to_owned())
        ]
    );
    let equal = case
        .hash(SyncRuleSide::Source, "x", "h1")
        .hash(SyncRuleSide::Target, "x", "h1")
        .plan();
    assert_eq!(
        equal.steps,
        [Step::Adopt {
            path: "x".to_owned(),
            hash: "h1".to_owned()
        }]
    );
    assert!(equal.hash_reads.is_empty());
}

#[test]
fn a_first_meeting_with_other_content_makes_a_conflict_copy() {
    let differs = Case::new(listing(&[("x", 4, 1)]), listing(&[("x", 4, 9)]), vec![])
        .hash(SyncRuleSide::Source, "x", "h1")
        .hash(SyncRuleSide::Target, "x", "h2")
        .plan();
    assert_eq!(differs.steps.len(), 2, "aside and copy");
    let other_size = Case::new(listing(&[("x", 4, 1)]), listing(&[("x", 5, 9)]), vec![]).plan();
    assert!(other_size.hash_reads.is_empty(), "the size already differs");
    assert_eq!(other_size.steps[1], copy("x", false));
}

#[test]
fn a_move_with_confirmed_content_moves_at_the_target() {
    let mut known = row("old", seen(7, 3), seen(7, 9));
    known.hash = Some("h7".to_owned());
    let case = Case::new(
        listing(&[("new", 7, 3)]),
        listing(&[("old", 7, 9)]),
        vec![known],
    );
    assert_eq!(
        case.plan().hash_reads,
        [(SyncRuleSide::Source, "new".to_owned())]
    );
    let moved = case.hash(SyncRuleSide::Source, "new", "h7").plan();
    assert_eq!(
        moved.steps,
        [Step::Move {
            side: SyncRuleSide::Target,
            from: "old".to_owned(),
            to: "new".to_owned(),
        }]
    );
}

#[test]
fn without_a_known_hash_a_move_is_a_new_file_and_a_deletion() {
    let case = Case::new(
        listing(&[("new", 7, 3)]),
        listing(&[("old", 7, 9)]),
        vec![row("old", seen(7, 3), seen(7, 9))],
    );
    let plan = case.plan();
    assert!(plan.hash_reads.is_empty());
    assert_eq!(
        plan.steps,
        [
            copy("new", false),
            Step::Keep {
                path: "old".to_owned()
            }
        ]
    );
}

#[test]
fn a_move_whose_content_differs_is_no_move() {
    let mut known = row("old", seen(7, 3), seen(7, 9));
    known.hash = Some("h7".to_owned());
    let plan = Case::new(
        listing(&[("new", 7, 3)]),
        listing(&[("old", 7, 9)]),
        vec![known],
    )
    .hash(SyncRuleSide::Source, "new", "other")
    .plan();
    assert_eq!(plan.steps[0], copy("new", false));
}

#[test]
fn excluded_paths_are_counted_and_left_out() {
    let mut case = Case::new(
        listing(&[("a.tmp", 1, 1), ("b.txt", 1, 1)]),
        listing(&[("c.tmp", 1, 1)]),
        vec![],
    );
    case.ignore = Some("*.tmp\n");
    let plan = case.plan();
    assert_eq!(plan.ignored, 2);
    assert_eq!(plan.steps, [copy("b.txt", false)]);
}

#[test]
fn a_file_excluded_after_the_first_run_is_left_alone_and_forgotten() {
    let mut case = Case::new(
        listing(&[("a.tmp", 1, 1)]),
        listing(&[]),
        vec![row("a.tmp", seen(1, 1), seen(1, 2))],
    )
    .mode(SyncRuleDeleteMode::Mirror);
    case.ignore = Some("*.tmp\n");
    let plan = case.plan();
    assert_eq!(
        plan.steps,
        [Step::Forget {
            path: "a.tmp".to_owned()
        }],
        "no copy, no deletion (FR-040, SC-009)"
    );
}

#[test]
fn folders_come_first_and_deletions_last() {
    let mut source = listing(&[("d/x", 1, 1)]);
    source.folders.insert("d".to_owned());
    source.folders.insert("empty".to_owned());
    let plan = Case::new(
        source,
        listing(&[("gone", 1, 9)]),
        vec![row("gone", seen(1, 1), seen(1, 9))],
    )
    .mode(SyncRuleDeleteMode::Mirror)
    .plan();
    assert_eq!(
        plan.steps,
        [
            Step::Folder {
                side: SyncRuleSide::Target,
                path: "d".to_owned()
            },
            Step::Folder {
                side: SyncRuleSide::Target,
                path: "empty".to_owned()
            },
            copy("d/x", false),
            Step::Delete {
                side: SyncRuleSide::Target,
                path: "gone".to_owned()
            },
        ]
    );
}

#[test]
fn a_file_the_source_cannot_read_is_not_deleted_at_the_target() {
    let plan = Case::new(
        unreadable(&[], "x"),
        listing(&[("x", 1, 9)]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .mode(SyncRuleDeleteMode::Mirror)
    .plan();
    assert_eq!(plan.steps, []);
}

#[test]
fn a_file_the_target_cannot_read_is_neither_replaced_nor_forgotten() {
    let plan = Case::new(
        listing(&[("x", 2, 2)]),
        unreadable(&[], "x"),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .mode(SyncRuleDeleteMode::Mirror)
    .plan();
    assert_eq!(plan.steps, []);
}

#[test]
fn a_file_below_a_left_out_folder_is_not_deleted() {
    let plan = Case::new(
        unreadable(&[], "photos"),
        listing(&[("photos/x", 1, 9)]),
        vec![row("photos/x", seen(1, 1), seen(1, 9))],
    )
    .plan();
    assert!(plan.steps.is_empty(), "{:?}", plan.steps);
}

#[test]
fn a_mirrored_file_that_became_a_folder_is_deleted_before_the_folder_is_made() {
    let mut source = listing(&[("x/a", 1, 5)]);
    source.folders.insert("x".to_owned());
    let mut case = Case::new(
        source,
        listing(&[("x", 1, 9)]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    );
    case.rule.delete_mode = SyncRuleDeleteMode::Mirror;
    let steps = case.plan().steps;
    assert_eq!(
        steps[..2],
        [
            Step::Delete {
                side: SyncRuleSide::Target,
                path: "x".to_owned(),
            },
            Step::Folder {
                side: SyncRuleSide::Target,
                path: "x".to_owned(),
            },
        ]
    );
    assert_eq!(steps[2..], [copy("x/a", false)]);
}

#[test]
fn a_file_where_the_source_has_a_folder_goes_aside_first() {
    let mut source = listing(&[("x/a", 1, 5)]);
    source.folders.insert("x".to_owned());
    let steps = Case::new(source, listing(&[("x", 3, 20)]), vec![])
        .plan()
        .steps;
    assert_eq!(
        steps[0],
        Step::Aside {
            side: SyncRuleSide::Target,
            path: "x".to_owned(),
            to: "x.conflict".to_owned(),
        }
    );
    assert_eq!(steps.len(), 3, "{steps:?}");
}

#[test]
fn a_folder_where_the_source_has_a_file_goes_aside_with_what_it_holds() {
    let mut target = listing(&[("x/a", 1, 9)]);
    target.folders.insert("x".to_owned());
    let plan = Case::new(
        listing(&[("x", 2, 5)]),
        target,
        vec![row("x/a", seen(1, 1), seen(1, 9))],
    )
    .plan();
    assert_eq!(
        plan.steps,
        [
            Step::Aside {
                side: SyncRuleSide::Target,
                path: "x".to_owned(),
                to: "x.conflict".to_owned(),
            },
            copy("x", false),
            Step::Forget {
                path: "x/a".to_owned(),
            },
        ]
    );
}
