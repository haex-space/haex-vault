//! The list of models in the settings and how grants replace earlier rows and forget session decisions.

use super::*;

#[test]
fn the_list_shows_the_usable_models_first_with_their_ceiling_then_the_others() {
    let s = setup();
    s.grant(1, "medium");
    remember(
        &s.ctx.db,
        s.extension,
        ("model", "low", &s.id(2)),
        "denied",
        1,
    );

    let entries = s.entries();

    let summary: Vec<(&str, Option<&str>, bool)> = entries
        .iter()
        .map(|e| (e.name.as_str(), e.ceiling.as_deref(), e.denied))
        .collect();
    assert_eq!(
        summary,
        [
            ("text", Some("medium"), false),
            ("other", None, true),
            ("vision", None, false)
        ]
    );
    assert_eq!(entries[0].place, "this_device");
    assert_eq!(entries[0].provider, "Test provider");
    assert!(entries[2].takes_images && !entries[0].takes_images);
    assert!(!entries[0].held);
}

#[test]
fn a_grant_replaces_every_earlier_row_of_the_model() {
    let s = setup();
    remember(
        &s.ctx.db,
        s.extension,
        ("model", "high", &s.id(0)),
        "denied",
        1,
    );
    s.grant(1, "high");
    s.grant(0, "low");
    s.grant(1, "none");

    // One row per model: the denial and the earlier ceiling are gone.
    let mut rows = s.model_rows();
    rows.sort();
    assert_eq!(
        rows,
        [
            ("low".into(), s.id(0), "granted".into()),
            ("none".into(), s.id(1), "granted".into())
        ]
    );
    // No default: the models come in the order they were granted.
    assert_eq!(
        s.usable(),
        [
            ("text".to_owned(), "none".to_owned()),
            ("vision".to_owned(), "low".to_owned())
        ]
    );
}

#[test]
fn stored_model_updates_forget_conflicting_session_decisions() {
    let s = setup();
    let held = |model_id: String, action: &str| Question {
        extension_id: s.extension,
        kind: PermissionKind::Model,
        action: action.into(),
        target: model_id,
    };
    let granted = held(s.id(0), "high");
    s.ctx
        .host
        .permissions
        .hold(&granted, PermissionStatus::Granted);
    let denied = held(s.id(1), "medium");
    s.ctx
        .host
        .permissions
        .hold(&denied, PermissionStatus::Denied);
    s.grant(0, "low");
    s.grant(1, "none");
    assert!(s
        .ctx
        .host
        .permissions
        .temporary(s.extension, PermissionKind::Model)
        .is_empty());
    // Granted at the same time: by model id.
    assert_eq!(
        s.usable(),
        [
            ("text".to_owned(), "none".to_owned()),
            ("vision".to_owned(), "low".to_owned())
        ]
    );
}
