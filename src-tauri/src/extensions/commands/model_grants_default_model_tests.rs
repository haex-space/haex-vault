//! How the default model is chosen, replaced, revoked and named in a question.

use super::*;

#[test]
fn the_default_model_comes_first_and_revoking_it_takes_the_default_away() {
    let s = setup();
    s.grant(0, "low");
    s.grant(1, "low");
    s.grant(2, "low");
    set_default(&s, Some(s.id(2))).unwrap();
    let names = |s: &Setup| -> Vec<String> { s.usable().into_iter().map(|(n, _)| n).collect() };
    assert_eq!(names(&s), ["other", "text", "vision"]);
    assert!(s.entries().iter().filter(|e| e.is_default).count() == 1);
    assert!(s
        .entries()
        .iter()
        .any(|e| e.is_default && e.name == "other"));

    revoke(
        &s.ctx.db,
        &s.ctx.host,
        ExtensionModelRevokeArgs {
            extension_id: s.extension.to_string(),
            model_id: s.id(2),
        },
    )
    .unwrap();

    assert_eq!(names(&s), ["text", "vision"]);
    assert_eq!(
        default_of(&s),
        None,
        "a model that is revoked is no default"
    );
    assert!(s
        .model_rows()
        .iter()
        .all(|(_, target, _)| *target != s.id(2)));
}

#[test]
fn a_new_default_replaces_the_old_one_and_a_new_grant_of_it_keeps_it() {
    let s = setup();
    s.grant(0, "low");
    s.grant(1, "low");
    set_default(&s, Some(s.id(0))).unwrap();
    set_default(&s, Some(s.id(1))).unwrap();
    assert_eq!(default_of(&s), Some(s.id(1)));

    // The user raises the effort of the default: it stays the default.
    s.grant(1, "high");
    assert_eq!(default_of(&s), Some(s.id(1)));

    // A denial takes the model away from the default.
    let (extension, denied) = (s.extension, s.id(1));
    s.ctx
        .db
        .write_blocking(move |tx| {
            grants::put(
                tx,
                extension,
                &denied,
                PermissionStatus::Denied,
                Level::None,
                3,
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(default_of(&s), None);
}

#[test]
fn only_a_model_the_extension_may_use_can_become_the_default() {
    let s = setup();
    s.grant(0, "low");
    set_default(&s, Some(s.id(0))).unwrap();

    // Never granted, and revoked after the list was loaded: both are refused and nothing changes.
    assert!(matches!(
        set_default(&s, Some(s.id(1))),
        Err(HaexError::InvalidInput { .. })
    ));
    revoke(
        &s.ctx.db,
        &s.ctx.host,
        ExtensionModelRevokeArgs {
            extension_id: s.extension.to_string(),
            model_id: s.id(0),
        },
    )
    .unwrap();
    assert!(matches!(
        set_default(&s, Some(s.id(0))),
        Err(HaexError::InvalidInput { .. })
    ));
    assert_eq!(default_of(&s), None, "the revocation took the default away");
    set_default(&s, None).unwrap();
}

#[test]
fn answering_a_question_can_make_the_picked_model_the_default() {
    let s = setup();
    s.start(image_step());
    let request = s
        .recorded
        .named("extension-permission-request")
        .pop()
        .unwrap();
    assert!(
        request.get("defaultModel").is_none(),
        "the extension has no default to name"
    );
    resolve(
        &s.ctx.db,
        &s.ctx.host,
        &*s.recorded,
        s.ctx.device,
        PermissionResolveArgs {
            request_id: request["requestId"].as_str().unwrap().to_owned(),
            decision: PermissionDecision::Allow,
            remember: true,
            model: Some(ExtensionModelPick {
                model_id: s.id(0),
                effort: "none".into(),
                make_default: true,
            }),
        },
        2,
    )
    .unwrap();
    assert_eq!(default_of(&s), Some(s.id(0)));
}

#[test]
fn the_question_names_the_default_that_cannot_take_the_job() {
    let s = setup();
    s.grant(1, "low");
    set_default(&s, Some(s.id(1))).unwrap();

    // `text` cannot read an image and no granted model can: a request for access asks for a grant
    // and names the default. (A job asks through the replacement question instead, which never
    // picks a model on its own: `model_jobs_ask_tests.rs`.)
    call(
        &s.ctx,
        "extension_model_access_request",
        &json!({ "needs": ["text", "image"] }),
    )
    .unwrap_err();
    let request = s
        .recorded
        .named("extension-permission-request")
        .pop()
        .unwrap();
    assert_eq!(request["defaultModel"], "text");
}
