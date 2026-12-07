//! That providers refused by the user or while a question is open are not used or offered.

use super::*;

#[test]
fn a_provider_refused_while_the_question_is_open_is_not_used() {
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
    let request = s.recorded.wait_for(|(name, _)| name == REPLACEMENT_EVENT);
    // The user refuses that provider in the settings while the question is still on screen.
    allow(
        &s,
        "modelDestination",
        "send",
        &cloud.id.to_string(),
        "denied",
    );
    assert!(s.ctx.host.replacements.answer(
        request["requestId"].as_str().unwrap(),
        Some(ModelReplacementAnswer {
            model_id: remote[0].id.clone(),
            effort: "none".into(),
            make_default: false,
        }),
    ));
    let data = completion(&s);

    assert_eq!(data["status"], "failed");
    assert_eq!(source.asked(), [local[0].id.clone()], "nothing was sent");
}

#[test]
fn a_provider_the_user_refused_is_not_offered() {
    let s = setup();
    let (_, local) = models(&s, "http://localhost:11434/v1", &["local"], false);
    let (cloud, remote) = models(&s, "https://api.example.com/v1", &["cloud"], false);
    scripted(
        &s,
        &[
            (&local[0].id, Script::Answer("".into())),
            (&remote[0].id, Script::Answer(GOOD.into())),
        ],
    );
    allow(&s, "model", "none", &local[0].id, "granted");
    allow(
        &s,
        "modelDestination",
        "send",
        &cloud.id.to_string(),
        "denied",
    );

    start(&s, &job(vec![step()])).unwrap();
    let data = completion(&s);

    // Nobody is left to offer, so the job fails without a question.
    assert_eq!(data["status"], "failed");
    assert!(!s
        .recorded
        .0
        .lock()
        .unwrap()
        .iter()
        .any(|(name, _)| name == REPLACEMENT_EVENT));
}

#[test]
fn a_refused_remote_destination_ends_the_start_without_asking_about_another_provider() {
    let s = setup();
    let (first, first_model) = models(&s, "https://first.example.com/v1", &["first"], false);
    let (_, second_model) = models(&s, "https://second.example.com/v1", &["second"], false);
    scripted(&s, &[]);
    allow(&s, "model", "none", "*", "granted");
    let extension = s.ctx.session.extension_id;
    let default = first_model[0].id.clone();
    let _ = second_model;
    s.ctx
        .db
        .write_blocking(move |tx| {
            crate::extensions::permissions::default_model::set(tx, extension, &default)
                .map_err(Into::into)
        })
        .unwrap();

    let first_prompt = prompt_of(start(&s, &job(vec![step()])));
    assert_eq!(first_prompt["target"], first.id.to_string());
    allow(
        &s,
        "modelDestination",
        "send",
        &first.id.to_string(),
        "denied",
    );

    assert_eq!(
        refused(start(&s, &job(vec![step()]))),
        (1002, json!("consent_denied"))
    );
    assert_eq!(
        s.recorded
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == PERMISSION_REQUEST)
            .count(),
        1,
        "no other provider is asked about"
    );
}
