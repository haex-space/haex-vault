//! How the default model takes a job, how a failing default holds it and how a declined question fails the step.

use super::*;

#[test]
fn the_default_model_takes_the_job_and_the_others_are_not_asked() {
    let s = setup();
    let (_, rows) = models(&s, "http://localhost:11434/v1", &["first", "second"], false);
    let source = scripted(
        &s,
        &[
            (&rows[0].id, Script::Answer(GOOD.into())),
            (&rows[1].id, Script::Answer(GOOD.into())),
        ],
    );
    allow(&s, "model", "none", "*", "granted");
    let (extension, default) = (s.ctx.session.extension_id, rows[1].id.clone());
    s.ctx
        .db
        .write_blocking(move |tx| {
            crate::extensions::permissions::default_model::set(tx, extension, &default)
                .map_err(Into::into)
        })
        .unwrap();

    start(&s, &job(vec![step()])).unwrap();
    let data = completion(&s);

    assert_eq!(data["status"], "completed");
    assert_eq!(source.asked(), [rows[1].id.clone()]);
}

#[test]
fn a_failing_default_holds_the_job_until_the_user_picks_another_model() {
    let s = setup();
    let (_, rows) = models(&s, "http://localhost:11434/v1", &["broken", "fine"], false);
    let source = scripted(
        &s,
        &[
            (&rows[0].id, Script::Answer("".into())),
            (&rows[1].id, Script::Answer(GOOD.into())),
        ],
    );
    allow(&s, "model", "none", &rows[0].id, "granted");
    let (extension, default) = (s.ctx.session.extension_id, rows[0].id.clone());
    s.ctx
        .db
        .write_blocking(move |tx| {
            crate::extensions::permissions::default_model::set(tx, extension, &default)
                .map_err(Into::into)
        })
        .unwrap();

    start(&s, &job(vec![step()])).unwrap();
    let question = answer_replacement(&s, Some((&rows[1].id, "none", true)));
    let data = completion(&s);

    assert_eq!(question["failedModel"], "broken");
    assert_eq!(question["failedWasDefault"], true);
    assert_eq!(question["outcome"], "unusable");
    let offered: Vec<_> = question["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        offered,
        ["fine"],
        "the model that failed is not offered again"
    );
    assert_eq!(data["status"], "completed");
    let attempts = &data["provenance"][0]["attempts"];
    assert_eq!(attempts[0]["outcome"], "unusable");
    assert_eq!(attempts[1]["model"], "fine");
    assert_eq!(attempts[1]["outcome"], "used");
    assert_eq!(source.asked(), [rows[0].id.clone(), rows[1].id.clone()]);
    assert_eq!(
        default_model(&s),
        Some(rows[1].id.clone()),
        "the tick made it the default"
    );
}

#[test]
fn a_declined_question_fails_the_step_with_the_first_models_error() {
    let s = setup();
    let (_, rows) = models(&s, "http://localhost:11434/v1", &["broken", "fine"], false);
    let source = scripted(
        &s,
        &[
            (&rows[0].id, Script::Answer("".into())),
            (&rows[1].id, Script::Answer(GOOD.into())),
        ],
    );
    allow(&s, "model", "none", &rows[0].id, "granted");

    start(&s, &job(vec![step()])).unwrap();
    answer_replacement(&s, None);
    let data = completion(&s);

    assert_eq!(data["status"], "failed");
    assert_eq!(data["error"]["code"], "unusable");
    assert_eq!(
        source.asked(),
        [rows[0].id.clone()],
        "nothing else is tried"
    );
}

#[test]
fn a_model_outside_the_device_without_consent_names_it_and_the_choice_is_the_consent() {
    let s = setup();
    let (_, local) = models(&s, "http://localhost:11434/v1", &["local"], false);
    let (cloud, remote) = models(&s, "https://api.example.com/v1", &["cloud"], false);
    let source = scripted(
        &s,
        &[
            (&local[0].id, Script::Answer("".into())),
            (&remote[0].id, Script::Answer(GOOD.into())),
        ],
    );
    allow(&s, "model", "none", &local[0].id, "granted");

    start(&s, &job(vec![step()])).unwrap();
    let question = answer_replacement(&s, Some((&remote[0].id, "none", false)));
    let data = completion(&s);

    assert_eq!(question["models"][0]["name"], "cloud");
    assert_eq!(question["models"][0]["needsConsent"], true);
    assert_eq!(
        question["models"][0]["host"], "api.example.com",
        "the question says where the job would go"
    );
    assert_eq!(question["transfer"]["kinds"][0], "text");
    assert_eq!(data["status"], "completed");
    assert_eq!(data["provenance"][0]["attempts"][1]["place"], "cloud");
    assert_eq!(source.asked(), [local[0].id.clone(), remote[0].id.clone()]);
    // The choice is remembered as the consent for that provider: the next job needs no question.
    let extension = s.ctx.session.extension_id;
    let consent: Vec<_> = s
        .ctx
        .db
        .read_blocking(move |q| {
            crate::extensions::permissions::store::rows_of(q, extension).map_err(Into::into)
        })
        .unwrap()
        .into_iter()
        .filter(|r| r.kind == "modelDestination")
        .map(|r| (r.target, r.status))
        .collect();
    assert_eq!(consent, [(cloud.id.to_string(), "granted".to_owned())]);
    assert_eq!(default_model(&s), None, "no tick, no default");
}
