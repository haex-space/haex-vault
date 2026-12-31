//! The storage dialog in the consent register (spec 126 T020).

use std::sync::mpsc;

use super::super::StorageState;
use super::*;

#[test]
fn a_new_or_changed_storage_needs_what_only_the_window_has() {
    assert_eq!(missing(DialogKind::Add), Some(Missing::Choice));
    assert_eq!(missing(DialogKind::Update), Some(Missing::Choice));
    assert_eq!(missing(DialogKind::Test), None);
    assert_eq!(missing(DialogKind::Remove), None);
}

#[test]
fn a_removal_is_for_good_and_names_the_storage() {
    let others = ["Photos".to_owned()];
    let facts = facts(DialogKind::Remove, "Notes", Some("Backup".into()), &others);

    assert_eq!(facts.effect, Effect::ForGood);
    assert!(facts.writes);
    assert_eq!(facts.target.as_deref(), Some("Backup"));
    assert_eq!(facts.affects, others);
    assert_eq!(facts.asker, Asker::Claimed("Notes".into()));
}

#[test]
fn the_first_answer_of_a_wait_counts() {
    let state = StorageState::default();
    let (answer, waiting) = mpsc::channel();
    assert!(state.open("storage-consent-1", "frame", answer));

    let _ = state.resolve("storage-consent-1", StorageAnswer::Cancel);

    assert!(!state.resolve_wait("storage-consent-1", 0, StorageAnswer::Cancel));
    assert!(waiting.try_recv().is_ok());
    assert!(waiting.try_recv().is_err());
}

#[test]
fn a_late_answer_does_not_reach_the_next_wait() {
    let state = StorageState::default();
    let (answer, waiting) = mpsc::channel();
    assert!(state.open("storage-consent-2", "frame", answer));

    state.next_wait("storage-consent-2");

    assert!(!state.resolve_wait("storage-consent-2", 0, StorageAnswer::Cancel));
    assert!(waiting.try_recv().is_err());
}
