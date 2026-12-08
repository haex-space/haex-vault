//! How a start asks for a model and how answers and denials are kept.

use super::*;

#[test]
fn a_wrong_effort_or_model_id_is_refused() {
    let s = setup();
    for (model_id, effort) in [
        (s.id(0), "bogus"),
        ("*".to_owned(), "low"),
        (String::new(), "low"),
    ] {
        let refused = set(
            &s.ctx.db,
            &s.ctx.host,
            ExtensionModelGrantArgs {
                extension_id: s.extension.to_string(),
                model_id,
                effort: effort.into(),
            },
            1,
        );
        assert!(
            matches!(refused, Err(HaexError::InvalidInput { .. })),
            "{effort}"
        );
    }
    assert!(s.model_rows().is_empty());
}

#[test]
fn a_start_without_a_grant_asks_with_the_models_that_fit() {
    let s = setup();

    let refused = s.start(image_step());

    assert_eq!(refused.code.as_u16(), 1004);
    assert_eq!(
        refused.details,
        Some(json!({
            "resourceType": "model", "action": "none", "target": s.id(0),
            "needs": ["text", "image"]
        }))
    );
    let question = s
        .recorded
        .named("extension-permission-request")
        .pop()
        .unwrap();
    assert_eq!(question["kind"], "model");
    let offered: Vec<&str> = question["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(offered, ["vision"], "only models that take images");

    // A text step offers every model, the proposed one first.
    s.start(text_step());
    let question = s
        .recorded
        .named("extension-permission-request")
        .pop()
        .unwrap();
    let offered: Vec<&str> = question["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        offered[0],
        question["target"]
            .as_str()
            .and_then(|id| s.models.iter().find(|m| m.id == id))
            .map(|m| m.name.as_str())
            .unwrap()
    );
    assert_eq!(offered.len(), 3);
}

#[test]
fn the_answer_keeps_the_picked_model_and_ceiling_remembered_or_for_the_session() {
    let s = setup();
    s.start(text_step());

    // The user picks another model than proposed and lowers the ceiling.
    s.answer(PermissionDecision::Allow, true, Some((s.id(2), "low")));

    assert_eq!(s.model_rows(), [("low".into(), s.id(2), "granted".into())]);
    assert_eq!(s.usable(), [("other".to_owned(), "low".to_owned())]);
    let resolved: Vec<Value> = s
        .recorded
        .named(FRAME_EVENT)
        .into_iter()
        .filter(|e| e["type"] == "extension:permission-resolved")
        .collect();
    // The frame hears the decision for the model its 1004 named and repeats its call.
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0]["data"]["decision"], "granted");

    // For the session only: nothing is written, the list says so.
    let fresh = setup();
    fresh.start(text_step());
    fresh.answer(
        PermissionDecision::Allow,
        false,
        Some((fresh.id(1), "high")),
    );
    assert!(fresh.model_rows().is_empty());
    let entry = fresh.entries().into_iter().next().unwrap();
    assert_eq!((entry.name.as_str(), entry.held), ("text", true));
    assert_eq!(entry.ceiling.as_deref(), Some("high"));
}

#[test]
fn a_denial_keeps_the_model_away_and_the_next_start_asks_for_another() {
    let s = setup();
    s.start(image_step());
    s.answer(PermissionDecision::Deny, true, None);

    assert_eq!(s.model_rows(), [("none".into(), s.id(0), "denied".into())]);
    // The only model that takes images is refused.
    let refused = s.start(image_step());
    assert_eq!(refused.code.as_u16(), 1002);

    // A text step still asks, for a model the user has not refused.
    let refused = s.start(text_step());
    assert_eq!(refused.code.as_u16(), 1004);
    assert_ne!(refused.details.unwrap()["target"], json!(s.id(0)));
}
