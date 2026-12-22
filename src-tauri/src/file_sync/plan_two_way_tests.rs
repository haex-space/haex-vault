//! The plan of a two-way rule: changes on either side, deletions, moves and first meetings.

use super::*;
use crate::file_sync::ignore::IGNORE_FILE;

#[test]
fn two_way_new_files_go_to_the_other_side() {
    let plan = Case::new(listing(&[("a", 1, 1)]), listing(&[("b", 1, 1)]), vec![])
        .both()
        .plan();
    assert_eq!(
        plan.steps,
        [
            copy_from(SyncRuleSide::Source, "a", false),
            copy_from(SyncRuleSide::Target, "b", false)
        ]
    );
}

#[test]
fn two_way_the_changed_side_wins() {
    let state = vec![
        row("x", seen(1, 1), seen(1, 9)),
        row("y", seen(1, 1), seen(1, 9)),
    ];
    let plan = Case::new(
        listing(&[("x", 2, 2), ("y", 1, 1)]),
        listing(&[("x", 1, 9), ("y", 3, 10)]),
        state,
    )
    .both()
    .plan();
    assert_eq!(
        plan.steps,
        [
            copy_from(SyncRuleSide::Source, "x", true),
            copy_from(SyncRuleSide::Target, "y", true)
        ]
    );
}

#[test]
fn two_way_both_changed_the_newer_keeps_the_name() {
    let state = vec![row("x", seen(1, 1), seen(1, 9))];
    // The times of both sides are compared only to choose the newer one (FR-012).
    let b_newer = Case::new(
        listing(&[("x", 2, 50)]),
        listing(&[("x", 3, 60)]),
        state.clone(),
    )
    .both()
    .plan();
    assert_eq!(
        b_newer.steps,
        [Step::Conflict {
            path: "x".to_owned(),
            keep: SyncRuleSide::Target,
            aside: "x.conflict".to_owned(),
        }]
    );
    let a_newer = Case::new(listing(&[("x", 2, 70)]), listing(&[("x", 3, 60)]), state)
        .both()
        .plan();
    assert!(matches!(
        a_newer.steps[0],
        Step::Conflict {
            keep: SyncRuleSide::Source,
            ..
        }
    ));
}

#[test]
fn two_way_deleted_against_changed_copies_the_change_back() {
    let state = vec![row("x", seen(1, 1), seen(1, 9))];
    let plan = Case::new(listing(&[]), listing(&[("x", 2, 10)]), state.clone())
        .both()
        .plan();
    assert_eq!(plan.steps, [copy_from(SyncRuleSide::Target, "x", false)]);
    let other_way = Case::new(listing(&[("x", 2, 2)]), listing(&[]), state)
        .both()
        .plan();
    assert_eq!(
        other_way.steps,
        [copy_from(SyncRuleSide::Source, "x", false)]
    );
}

#[test]
fn two_way_a_deletion_follows_the_delete_mode_on_the_other_side() {
    let state = vec![row("x", seen(1, 1), seen(1, 9))];
    let deleted_on_b = Case::new(listing(&[("x", 1, 1)]), listing(&[]), state.clone()).both();
    assert_eq!(
        deleted_on_b.plan().steps,
        [Step::Delete {
            side: SyncRuleSide::Source,
            path: "x".to_owned()
        }]
    );
    assert_eq!(
        deleted_on_b.mode(SyncRuleDeleteMode::Ask).plan().steps,
        [Step::Pending {
            side: SyncRuleSide::Source,
            path: "x".to_owned()
        }]
    );
    let kept = Case::new(listing(&[]), listing(&[("x", 1, 9)]), state)
        .both()
        .mode(SyncRuleDeleteMode::Keep);
    assert_eq!(
        kept.plan().steps,
        [Step::Keep {
            path: "x".to_owned()
        }]
    );
}

#[test]
fn two_way_a_kept_file_is_not_copied_back() {
    let mut known = row("x", seen(1, 1), seen(1, 9));
    known.kept = true;
    let plan = Case::new(listing(&[]), listing(&[("x", 2, 10)]), vec![known])
        .both()
        .plan();
    assert!(plan.steps.is_empty(), "{plan:?}");
}

#[test]
fn two_way_gone_on_both_sides_the_state_goes() {
    let plan = Case::new(
        listing(&[]),
        listing(&[]),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .both()
    .plan();
    assert_eq!(
        plan.steps,
        [Step::Forget {
            path: "x".to_owned()
        }]
    );
}

#[test]
fn two_way_a_move_on_either_side_moves_on_the_other() {
    let mut known = row("old", seen(7, 3), seen(7, 9));
    known.hash = Some("h7".to_owned());
    let moved_on_b = Case::new(
        listing(&[("old", 7, 3)]),
        listing(&[("sub/new", 7, 9)]),
        vec![known.clone()],
    )
    .both();
    assert_eq!(
        moved_on_b.plan().hash_reads,
        [(SyncRuleSide::Target, "sub/new".to_owned())]
    );
    assert_eq!(
        moved_on_b
            .hash(SyncRuleSide::Target, "sub/new", "h7")
            .plan()
            .steps,
        [Step::Move {
            side: SyncRuleSide::Source,
            from: "old".to_owned(),
            to: "sub/new".to_owned(),
        }]
    );
    let moved_on_a = Case::new(
        listing(&[("new", 7, 3)]),
        listing(&[("old", 7, 9)]),
        vec![known],
    )
    .both()
    .hash(SyncRuleSide::Source, "new", "h7")
    .plan();
    assert_eq!(
        moved_on_a.steps,
        [Step::Move {
            side: SyncRuleSide::Target,
            from: "old".to_owned(),
            to: "new".to_owned(),
        }]
    );
}

#[test]
fn two_way_two_move_candidates_are_told_apart_by_the_hash() {
    let mut known = row("old", seen(7, 3), seen(7, 9));
    known.hash = Some("h7".to_owned());
    let case = Case::new(
        listing(&[("one", 7, 3), ("two", 7, 3)]),
        listing(&[("old", 7, 9)]),
        vec![known],
    )
    .both();
    assert_eq!(
        case.plan().hash_reads,
        [
            (SyncRuleSide::Source, "one".to_owned()),
            (SyncRuleSide::Source, "two".to_owned())
        ]
    );
    let plan = case
        .hash(SyncRuleSide::Source, "one", "other")
        .hash(SyncRuleSide::Source, "two", "h7")
        .plan();
    assert_eq!(
        plan.steps,
        [
            Step::Move {
                side: SyncRuleSide::Target,
                from: "old".to_owned(),
                to: "two".to_owned(),
            },
            copy_from(SyncRuleSide::Source, "one", false),
        ]
    );
}

#[test]
fn two_way_first_meeting_adopts_equal_and_conflicts_on_other_content() {
    let case = Case::new(
        listing(&[("same", 4, 1), ("other", 4, 1), ("size", 4, 1)]),
        listing(&[("same", 4, 9), ("other", 4, 9), ("size", 5, 9)]),
        vec![],
    )
    .both();
    let first = case.plan();
    assert_eq!(first.hash_reads.len(), 4, "same and other, both sides");
    let plan = case
        .hash(SyncRuleSide::Source, "same", "h")
        .hash(SyncRuleSide::Target, "same", "h")
        .hash(SyncRuleSide::Source, "other", "h1")
        .hash(SyncRuleSide::Target, "other", "h2")
        .plan();
    assert_eq!(
        plan.steps,
        [
            Step::Conflict {
                path: "other".to_owned(),
                keep: SyncRuleSide::Target,
                aside: "other.conflict".to_owned(),
            },
            Step::Conflict {
                path: "size".to_owned(),
                keep: SyncRuleSide::Target,
                aside: "size.conflict".to_owned(),
            },
            Step::Adopt {
                path: "same".to_owned(),
                hash: "h".to_owned()
            },
        ]
    );
}

#[test]
fn two_way_differing_exclusion_files_merge() {
    let plan = Case::new(
        listing(&[(IGNORE_FILE, 4, 1)]),
        listing(&[(IGNORE_FILE, 6, 9)]),
        vec![],
    )
    .both()
    .plan();
    assert_eq!(
        plan.steps,
        [Step::MergeIgnore {
            aside_source: ".haex-ignore.conflict".to_owned(),
            aside_target: ".haex-ignore.conflict2".to_owned(),
        }]
    );
}

#[test]
fn two_way_copies_create_their_folders_but_empty_folders_stay() {
    let mut target = listing(&[("d/e/x", 1, 1)]);
    target
        .folders
        .extend(["d".to_owned(), "d/e".to_owned(), "empty".to_owned()]);
    let plan = Case::new(listing(&[]), target, vec![]).both().plan();
    assert_eq!(
        plan.steps,
        [
            Step::Folder {
                side: SyncRuleSide::Source,
                path: "d/e".to_owned()
            },
            copy_from(SyncRuleSide::Target, "d/e/x", false),
        ]
    );
}

#[test]
fn two_way_a_file_one_side_cannot_read_is_not_deleted_on_the_other() {
    let plan = Case::new(
        listing(&[("x", 1, 1)]),
        unreadable(&[], "x"),
        vec![row("x", seen(1, 1), seen(1, 9))],
    )
    .both()
    .plan();
    assert_eq!(plan.steps, []);
}
