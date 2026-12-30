//! The storage dialog in the consent register (spec 126 T020).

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
    let facts = facts(DialogKind::Remove, "Notes", Some("Backup".into()));

    assert_eq!(facts.effect, Effect::ForGood);
    assert!(facts.writes);
    assert_eq!(facts.target.as_deref(), Some("Backup"));
    assert_eq!(facts.asker, Asker::Claimed("Notes".into()));
}
