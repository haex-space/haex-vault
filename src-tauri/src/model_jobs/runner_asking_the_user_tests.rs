//! When the user is asked to pick another model, and what happens on each answer.

use super::*;

#[tokio::test]
async fn when_the_model_fails_the_user_is_asked_and_the_chosen_model_is_used_once() {
    let first = candidate("first", Level::None, None);
    let chosen = candidate("chosen", Level::Low, None);
    let source = FakeSource::with(&[
        (&first.model.id, Script::Answer("".into())),
        (&chosen.model.id, Script::Answer(GOOD.into())),
    ]);
    let replace = ScriptedReplace::answering(vec![Some(chosen.clone())]);
    let mut deadline = Instant::now() + Duration::from_secs(60);

    let run = run_step(
        source.as_ref(),
        &step(json!({})),
        &Start::Model(Box::new(first.clone())),
        &replace,
        &CancellationToken::new(),
        &mut deadline,
        None,
    )
    .await;

    assert_eq!(
        run.end,
        StepEnd::Used(json!({ "texts": ["Das ist ein Test."] }))
    );
    assert_eq!(
        outcomes(&run),
        [
            ("first".into(), Outcome::Unusable, Some("empty".into())),
            ("chosen".into(), Outcome::Used, None),
        ]
    );
    assert_eq!(replace.questions(), 1, "asked once, after the first model");
    assert_eq!(
        replace.asked.lock().unwrap()[0],
        ("first".to_owned(), vec![first.model.id.clone()])
    );
    assert_eq!(source.asked(), [first.model.id.clone(), chosen.model.id]);
}

#[tokio::test]
async fn a_declined_question_ends_the_step_with_the_reason_of_the_first_model() {
    let model = candidate("first", Level::None, None);
    let source = FakeSource::with(&[(&model.model.id, Script::Answer("".into()))]);
    let replace = ScriptedReplace::answering(vec![None]);
    let mut deadline = Instant::now() + Duration::from_secs(60);

    let run = run_step(
        source.as_ref(),
        &step(json!({})),
        &Start::Model(Box::new(model)),
        &replace,
        &CancellationToken::new(),
        &mut deadline,
        None,
    )
    .await;

    assert_eq!(replace.questions(), 1);
    assert_eq!(
        run.end,
        StepEnd::Failed(super::super::errors::JobErrorCode::Unusable, "empty".into())
    );
}

#[tokio::test]
async fn a_model_that_works_is_never_replaced_and_nobody_is_asked() {
    let models = ["a", "b"].map(|name| candidate(name, Level::None, None));
    let source = FakeSource::with(&[
        (&models[0].model.id, Script::Answer(GOOD.into())),
        (&models[1].model.id, Script::Answer(GOOD.into())),
    ]);

    let (run, replace) = run_choosing(source.as_ref(), &step(json!({})), &models).await;

    assert!(matches!(run.end, StepEnd::Used(_)));
    assert_eq!(replace.questions(), 0);
    assert_eq!(source.asked(), std::slice::from_ref(&models[0].model.id));
}

#[tokio::test]
async fn a_failing_model_is_never_followed_by_another_one_the_user_did_not_choose() {
    let models = ["first", "ready"].map(|name| candidate(name, Level::None, None));
    let source = FakeSource::with(&[
        (&models[0].model.id, Script::Answer("".into())),
        (&models[1].model.id, Script::Answer(GOOD.into())),
    ]);

    // The user declines: the model that could take over is not asked behind their back.
    let run = run(source.as_ref(), &step(json!({})), &models[0]).await;

    assert_eq!(
        run.end,
        StepEnd::Failed(super::super::errors::JobErrorCode::Unusable, "empty".into())
    );
    assert_eq!(source.asked(), std::slice::from_ref(&models[0].model.id));
    assert_eq!(outcomes(&run).len(), 1);
}

#[tokio::test]
async fn an_unreachable_model_asks_the_user_with_the_kind_and_the_reason() {
    let model = candidate("offline", Level::None, None);
    let source = FakeSource::with(&[(&model.model.id, Script::Unbuildable("no".into()))]);
    let replace = ScriptedReplace::default();
    let mut deadline = Instant::now() + Duration::from_secs(60);

    run_step(
        source.as_ref(),
        &step(json!({})),
        &Start::Model(Box::new(model.clone())),
        &replace,
        &CancellationToken::new(),
        &mut deadline,
        None,
    )
    .await;

    let failures = replace.failures.lock().unwrap();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, FailedKind::Unavailable);
    assert_eq!(failures[0].model_id, model.model.id);
    assert_eq!(
        failures[0].reason.as_deref(),
        Some("the model adapter is unavailable")
    );
}

#[tokio::test]
async fn a_default_that_cannot_take_the_step_asks_before_any_request_is_sent() {
    let default = candidate("text-only", Level::None, None);
    let chosen = candidate("vision", Level::Low, None);
    let source = FakeSource::with(&[
        (&default.model.id, Script::Answer(GOOD.into())),
        (&chosen.model.id, Script::Answer(GOOD.into())),
    ]);
    let replace = ScriptedReplace::answering(vec![Some(chosen.clone())]);
    let mut deadline = Instant::now() + Duration::from_secs(60);

    let run = run_step(
        source.as_ref(),
        &step(json!({})),
        &Start::Ask(blocked(&default, Cause::CannotTake)),
        &replace,
        &CancellationToken::new(),
        &mut deadline,
        None,
    )
    .await;

    assert_eq!(
        source.asked(),
        std::slice::from_ref(&chosen.model.id),
        "the default is never asked, only the model the user chose"
    );
    assert!(matches!(run.end, StepEnd::Used(_)));
    assert_eq!(
        outcomes(&run),
        [
            (
                "text-only".into(),
                Outcome::Unavailable,
                Some("it cannot take images".into())
            ),
            ("vision".into(), Outcome::Used, None),
        ],
        "the provenance names the model that was not asked and the one that was"
    );
    assert_eq!(run.attempts[0].effort, "none");
    assert_eq!(
        replace.asked.lock().unwrap()[0],
        ("text-only".to_owned(), vec![default.model.id.clone()])
    );
    let failures = replace.failures.lock().unwrap();
    assert_eq!(failures[0].kind, FailedKind::CannotTake);
    assert_eq!(failures[0].reason.as_deref(), Some("it cannot take images"));
}

#[tokio::test]
async fn a_default_that_is_not_available_asks_before_any_request_and_declining_ends_the_step() {
    let default = candidate("withdrawn", Level::None, None);
    let spare = candidate("spare", Level::None, None);
    let source = FakeSource::with(&[
        (&default.model.id, Script::Answer(GOOD.into())),
        (&spare.model.id, Script::Answer(GOOD.into())),
    ]);
    let replace = ScriptedReplace::answering(vec![None]);
    let mut deadline = Instant::now() + Duration::from_secs(60);

    let run = run_step(
        source.as_ref(),
        &step(json!({})),
        &Start::Ask(blocked(&default, Cause::NotAvailable)),
        &replace,
        &CancellationToken::new(),
        &mut deadline,
        None,
    )
    .await;

    assert!(source.asked().is_empty(), "no request was sent at all");
    assert_eq!(replace.questions(), 1);
    assert_eq!(
        replace.failures.lock().unwrap()[0].kind,
        FailedKind::NotAvailable
    );
    assert_eq!(
        run.end,
        StepEnd::Failed(
            super::super::errors::JobErrorCode::NoCapableModel,
            "the model is not available to the extension".into()
        ),
        "declined: the step ends with the failure of the first model"
    );
    assert_eq!(run.attempts.len(), 1);
}

#[tokio::test]
async fn a_default_the_vault_no_longer_has_is_asked_about_without_a_name_in_the_provenance() {
    let spare = candidate("spare", Level::None, None);
    let source = FakeSource::with(&[(&spare.model.id, Script::Answer(GOOD.into()))]);
    let replace = ScriptedReplace::answering(vec![Some(spare.clone())]);
    let mut deadline = Instant::now() + Duration::from_secs(60);

    let run = run_step(
        source.as_ref(),
        &step(json!({})),
        &Start::Ask(Blocked {
            id: "gone".into(),
            known: None,
            cause: Cause::NotAvailable,
            reason: "the model is not available to the extension".into(),
        }),
        &replace,
        &CancellationToken::new(),
        &mut deadline,
        None,
    )
    .await;

    assert!(matches!(run.end, StepEnd::Used(_)));
    assert_eq!(outcomes(&run), [("spare".into(), Outcome::Used, None)]);
    let failures = replace.failures.lock().unwrap();
    assert_eq!(
        (
            failures[0].model_id.as_str(),
            failures[0].model_name.as_str()
        ),
        ("gone", "")
    );
    assert_eq!(source.asked(), std::slice::from_ref(&spare.model.id));
}

#[tokio::test]
async fn the_model_chosen_after_a_question_that_fails_asks_again_and_is_not_asked_twice() {
    let default = candidate("text-only", Level::None, None);
    let chosen = candidate("vision", Level::None, None);
    let source = FakeSource::with(&[(&chosen.model.id, Script::Answer("".into()))]);
    let replace = ScriptedReplace::answering(vec![Some(chosen.clone()), None]);
    let mut deadline = Instant::now() + Duration::from_secs(60);

    let run = run_step(
        source.as_ref(),
        &step(json!({})),
        &Start::Ask(blocked(&default, Cause::CannotTake)),
        &replace,
        &CancellationToken::new(),
        &mut deadline,
        None,
    )
    .await;

    assert_eq!(replace.questions(), 2);
    assert_eq!(
        replace.asked.lock().unwrap()[1].1,
        [default.model.id.clone(), chosen.model.id.clone()],
        "the second question knows both"
    );
    assert!(matches!(
        run.end,
        StepEnd::Failed(super::super::errors::JobErrorCode::Unusable, _)
    ));
}
