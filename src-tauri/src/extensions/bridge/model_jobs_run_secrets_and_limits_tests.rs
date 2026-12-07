//! That no answer or event carries a key or an address, and the limits on running jobs and wishes above the ceiling.

use super::*;

#[test]
fn no_answer_or_event_holds_a_key_or_an_address() {
    let s = setup();
    let address = "http://10.0.0.5:8080/v1";
    let (server, rows) = models(&s, address, &["school"], false);
    scripted(
        &s,
        &[(
            &rows[0].id,
            Script::StreamFails(format!(
                "POST {address}/chat/completions with {KEY}: {PROVIDER_BODY}"
            )),
        )],
    );
    allow(&s, "model", "low", &rows[0].id, "granted");
    allow(
        &s,
        "modelDestination",
        "send",
        &server.id.to_string(),
        "granted",
    );

    let answer = start(&s, &job(vec![step()])).unwrap();
    let data = completion(&s);
    let list = call(&s.ctx, "extension_model_list", &json!({})).unwrap();

    assert_eq!(data["status"], "failed");
    assert_eq!(data["error"]["code"], "unavailable");
    assert_eq!(data["error"]["stepId"], "fix");
    for text in [answer.to_string(), data.to_string(), list.to_string()] {
        for secret in [KEY, address, "10.0.0.5", PROVIDER_BODY] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
}

#[test]
fn a_successful_result_never_carries_a_key_or_an_address() {
    let s = setup();
    let address = "http://10.0.0.5:8080/v1";
    let (server, rows) = models(&s, address, &["school"], false);
    scripted(
        &s,
        &[(
            &rows[0].id,
            Script::Answer(format!(r#"{{"texts":["{KEY} {address}"]}}"#)),
        )],
    );
    allow(&s, "model", "low", &rows[0].id, "granted");
    allow(
        &s,
        "modelDestination",
        "send",
        &server.id.to_string(),
        "granted",
    );

    let answer = start(&s, &job(vec![step()])).unwrap();
    let data = completion(&s);

    assert_eq!(data["status"], "failed");
    assert_eq!(data["error"]["code"], "unusable");
    for secret in [KEY, address, "10.0.0.5"] {
        assert!(!answer.to_string().contains(secret));
        assert!(!data.to_string().contains(secret));
    }
}

#[test]
fn a_frame_runs_two_jobs_at_most_and_a_closed_frame_hears_nothing() {
    let s = setup();
    let (_, rows) = models(&s, "http://localhost:11434/v1", &["slow"], false);
    let source = scripted(&s, &[(&rows[0].id, Script::Hang)]);
    allow(&s, "model", "low", &rows[0].id, "granted");

    start(&s, &job(vec![step()])).unwrap();
    start(&s, &job(vec![step()])).unwrap();
    assert_eq!(
        refused(start(&s, &job(vec![step()]))),
        (7000, json!("active_jobs"))
    );

    let owner = JobOwner {
        extension_id: s.ctx.session.extension_id,
        frame: s.ctx.session.frame.clone(),
    };
    source.wait_until_asked(2);
    assert_eq!(s.ctx.host.model_jobs().cancel_owned_by(&owner), 2);
    source.wait_until_dropped(2);
    assert_eq!(source.dropped.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert!(
        !s.recorded
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|(_, payload)| payload["type"] == COMPLETED_EVENT),
        "no event to a closed frame"
    );
}

#[test]
fn a_wish_above_the_ceiling_is_capped_and_the_provenance_names_what_was_sent() {
    let s = setup();
    let server = provider(
        ProviderKind::ApiKey,
        Some("http://localhost:11434/v1"),
        None,
    );
    let levels = ModelCapabilities {
        reasoning: Some(ReasoningControl::Presets {
            options: ["low", "medium", "high"]
                .iter()
                .map(|id| ReasoningOption {
                    id: (*id).into(),
                    label: (*id).into(),
                })
                .collect(),
        }),
        ..Default::default()
    };
    let row = model_row(&server, "thinker", Some(levels));
    store_models(&s.ctx.db, &server, std::slice::from_ref(&row));
    let source = scripted(&s, &[(&row.id, Script::Answer(GOOD.into()))]);
    allow(&s, "model", "medium", &row.id, "granted");
    start(&s, &job(vec![step()])).unwrap();
    let data = completion(&s);

    assert_eq!(data["provenance"][0]["attempts"][0]["effort"], "medium");
    let seen = source.seen.lock().unwrap();
    assert_eq!(seen[0].1.reasoning_option.as_deref(), Some("medium"));
}
