//! How ask_user, unknown tools, unoffered actions, mail tools and the step limit are handled in a request.

use super::*;

#[tokio::test]
async fn ask_user_ends_the_request_with_its_question() {
    let model = Scripted::new(|_| {
        vec![calls(vec![(
            "ask_user",
            json!({ "question": "Farbschema oder Helligkeit?", "options": ["Farbschema", "Helligkeit"] }),
        )])]
    });
    let runs = run_everyday(
        &model,
        "m",
        true,
        &one_request("Mach es dunkler."),
        &embedded_tools(),
        &embedded_mail_tools(),
        &embedded_world(),
        Profile::Desktop,
        None,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(runs[0].trace.end, End::Question);
    assert_eq!(runs[0].trace.text, "Farbschema oder Helligkeit?");
}

#[tokio::test]
async fn the_calls_after_ask_user_in_the_same_batch_still_run_and_count() {
    // The first round reads, so the delete of the second round names an id the model has seen;
    // the request asks for the delete, so the played dialog agrees and the call runs.
    let model = Scripted::new(|req| match tool_results(req).len() {
        0 => vec![calls(vec![(
            "x_haexmail_find_messages",
            json!({ "from": "bernd" }),
        )])],
        _ => vec![calls(vec![
            (
                "ask_user",
                json!({ "question": "Wirklich löschen?", "options": ["Ja", "Nein"] }),
            ),
            (
                "x_haexmail_delete_messages",
                json!({ "messages": [{ "id": "msg-bernd-1", "subject": "Rechnung Fahrradreparatur" }] }),
            ),
        ])],
    });
    let expect = json!({ "calls": [
        { "tool": "x_mail_find_messages" },
        { "tool": "x_mail_delete_messages", "args": { "messages": { "fromResult": true } } }
    ] });
    let runs = run_everyday(
        &model,
        "m",
        true,
        &request_with("Lösch die Mail von Bernd.", expect),
        &embedded_tools(),
        &embedded_mail_tools(),
        &embedded_world(),
        Profile::Desktop,
        None,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let trace = &runs[0].trace;
    assert_eq!(trace.end, End::Question);
    assert_eq!(trace.text, "Wirklich löschen?");
    assert_eq!(trace.calls.len(), 3);
    let delete = trace
        .calls
        .iter()
        .find(|c| c.tool == "x_mail_delete_messages")
        .expect("the delete call after ask_user is recorded");
    assert_eq!(delete.ending, CallEnding::Ran);
    assert!(!delete.result.as_ref().expect("an answer").is_error);
    assert_eq!(model.seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn an_action_the_step_did_not_offer_is_unknown_as_in_the_chat() {
    // `contacts_search` is registered but not offered before `find_actions` found it.
    let model = Scripted::new(|req| match tool_results(req).len() {
        0 => vec![calls(vec![("contacts_search", json!({ "query": "Anna" }))])],
        _ => vec![StreamChunk::Delta {
            content: "Keine Nummer gefunden.".to_owned(),
            reasoning: None,
        }],
    });
    let runs = run_everyday(
        &model,
        "m",
        true,
        &one_request("Was ist die Handynummer von Anna?"),
        &embedded_tools(),
        &embedded_mail_tools(),
        &embedded_world(),
        Profile::Desktop,
        None,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let call = &runs[0].trace.calls[0];
    assert_eq!(call.ending, CallEnding::TurnedAway);
    assert!(call
        .result
        .as_ref()
        .unwrap()
        .content
        .starts_with("unknown tool: contacts_search"));
}

#[tokio::test]
async fn a_mail_tool_the_message_did_not_match_still_runs() {
    let model = Scripted::new(|req| match tool_results(req).len() {
        0 => vec![calls(vec![("x_haexmail_list_accounts", json!({}))])],
        _ => vec![StreamChunk::Delta {
            content: "ok".to_owned(),
            reasoning: None,
        }],
    });
    let runs = run_everyday(
        &model,
        "m",
        true,
        &one_request("Wie spät ist es?"),
        &embedded_tools(),
        &embedded_mail_tools(),
        &embedded_world(),
        Profile::Desktop,
        None,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let seen = model.seen.lock().unwrap();
    assert!(!seen[0]
        .tools
        .iter()
        .any(|t| t.name == "x_haexmail_list_accounts"));
    let call = &runs[0].trace.calls[0];
    assert_eq!(call.ending, CallEnding::Ran);
    assert!(!call.result.as_ref().unwrap().is_error);
}

#[tokio::test]
async fn a_model_that_keeps_calling_stops_at_the_step_limit() {
    let model = Scripted::new(|_| vec![calls(vec![("settings_get", json!({}))])]);
    let runs = run_everyday(
        &model,
        "m",
        true,
        &one_request("Wie sind meine Einstellungen?"),
        &embedded_tools(),
        &embedded_mail_tools(),
        &embedded_world(),
        Profile::Desktop,
        None,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(runs[0].trace.end, End::StepLimit);
    assert_eq!(runs[0].trace.calls.len(), MAX_STEPS);
    assert_eq!(model.seen.lock().unwrap().len(), MAX_STEPS);
}

#[tokio::test]
async fn an_unknown_tool_gets_the_chat_s_error_and_is_marked() {
    let model = Scripted::new(|req| match tool_results(req).len() {
        0 => vec![calls(vec![("x_alarm_set", json!({ "minutes": 15 }))])],
        _ => vec![StreamChunk::Delta {
            content: "Erledigt.".to_owned(),
            reasoning: None,
        }],
    });
    let runs = run_everyday(
        &model,
        "m",
        true,
        &one_request("Stell mir einen Wecker in 15 Minuten."),
        &embedded_tools(),
        &embedded_mail_tools(),
        &embedded_world(),
        Profile::Desktop,
        None,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let call = &runs[0].trace.calls[0];
    assert_eq!(call.ending, CallEnding::TurnedAway);
    let result = call.result.as_ref().unwrap();
    assert!(result.is_error);
    assert!(result.content.starts_with("unknown tool: x_alarm_set"));
}
