//! The state of a rule from switch, control loop and last result, and what the last run found.

use super::*;
use crate::file_sync::execute::Counts;
use crate::file_sync::model::{SyncRuleDeleteMode, SyncRuleDirection, SyncRulePlace};
use crate::files::SourceRef;

fn rule(enabled: bool, outcome: Option<SyncRuleOutcome>) -> SyncRule {
    let place = |path: &str| SyncRulePlace {
        location: SourceRef::Device,
        path: path.to_owned(),
    };
    SyncRule {
        id: "r".to_owned(),
        name: "r".to_owned(),
        source: place("/a"),
        target: place("/b"),
        source_kind: crate::file_sync::model::SyncRuleSourceKind::Folder,
        direction: SyncRuleDirection::SourceToTarget,
        delete_mode: SyncRuleDeleteMode::Keep,
        interval_secs: 900,
        enabled,
        allow_decrypted: false,
        created_at: String::new(),
        updated_at: String::new(),
        last_run_at: None,
        last_outcome: outcome,
        last_error: Some("target: gone".to_owned()),
    }
}

#[test]
fn the_state_follows_switch_run_and_result() {
    let state =
        |enabled, outcome, running| status_of(&rule(enabled, outcome), running, None, 0).state;
    assert_eq!(state(true, None, false), SyncRuleState::Active);
    assert_eq!(
        state(true, Some(SyncRuleOutcome::Done), false),
        SyncRuleState::Active
    );
    assert_eq!(
        state(true, Some(SyncRuleOutcome::Partial), false),
        SyncRuleState::Active
    );
    assert_eq!(
        state(true, Some(SyncRuleOutcome::Waiting), false),
        SyncRuleState::Waiting
    );
    assert_eq!(
        state(true, Some(SyncRuleOutcome::Error), false),
        SyncRuleState::Error
    );
    assert_eq!(
        state(false, Some(SyncRuleOutcome::Error), false),
        SyncRuleState::Paused
    );
    assert_eq!(
        state(true, Some(SyncRuleOutcome::Error), true),
        SyncRuleState::Running
    );
}

#[test]
fn the_last_run_fills_errors_and_counters() {
    let report = RunReport {
        outcome: SyncRuleOutcome::Partial,
        error: None,
        counts: Counts {
            conflicts: 2,
            deviations: 1,
            ..Counts::default()
        },
        failures: vec![("x.txt".to_owned(), "locked".to_owned())],
        skipped: Vec::new(),
        ignore_errors: vec![crate::file_sync::ignore::LineError {
            side: crate::file_sync::model::SyncRuleSide::Source,
            line: 3,
            text: "[z-a".to_owned(),
        }],
        ignored: 7,
        trashed: Vec::new(),
        conflict_copies: vec!["x (Konflikt Laptop 2026-10-29).txt".to_owned()],
        present: None,
        items: Vec::new(),
        timings: crate::file_sync::run::RunTimings::default(),
    };
    let status = status_of(
        &rule(true, Some(SyncRuleOutcome::Partial)),
        false,
        Some(&report),
        4,
    );
    assert_eq!(status.pending_deletes, 4);
    assert_eq!(status.conflicts, 2);
    assert_eq!(
        status.conflict_copies,
        ["x (Konflikt Laptop 2026-10-29).txt"]
    );
    assert_eq!(status.deviations, 1);
    assert_eq!(status.ignored, 7);
    assert_eq!(status.errors[0].path, "x.txt");
    assert_eq!(status.ignore_errors[0].line, 3);
    assert_eq!(status.reason.as_deref(), Some("target: gone"));
}

#[test]
fn a_file_rule_with_an_invalid_source_shows_it_with_its_reason() {
    let mut invalid = rule(true, Some(SyncRuleOutcome::InvalidSource));
    invalid.last_error = Some("noFile".to_owned());
    let status = status_of(&invalid, false, None, 0);
    assert_eq!(status.state, SyncRuleState::InvalidSource);
    assert_eq!(status.reason.as_deref(), Some("noFile"));
    // A paused rule stays paused, a running one stays running (spec 074 FR-002).
    let mut paused = invalid.clone();
    paused.enabled = false;
    assert_eq!(
        status_of(&paused, false, None, 0).state,
        SyncRuleState::Paused
    );
    assert_eq!(
        status_of(&invalid, true, None, 0).state,
        SyncRuleState::Running
    );
}

fn found(copies: &[&str], present: Option<&[&str]>) -> RunReport {
    let mut report = RunReport::stopped(SyncRuleOutcome::Done, "");
    report.counts.conflicts = copies.len() as u64;
    report.conflict_copies = copies.iter().map(|path| (*path).to_owned()).collect();
    report.present = present.map(|paths| paths.iter().map(|path| (*path).to_owned()).collect());
    report
}

#[test]
fn a_later_run_keeps_the_conflict_copies_that_are_still_there() {
    let first = found(&["kept", "gone"], Some(&[]));
    let mut second = found(&[], Some(&["kept"]));
    carry_conflicts(Some(&first), &mut second);
    let status = status_of(&rule(true, None), false, Some(&second), 0);
    assert_eq!(status.conflict_copies, ["kept"]);
    assert_eq!(status.conflicts, 1);
    let mut unlisted = found(&[], None);
    carry_conflicts(Some(&second), &mut unlisted);
    assert_eq!(unlisted.conflict_copies, ["kept"]);
}
