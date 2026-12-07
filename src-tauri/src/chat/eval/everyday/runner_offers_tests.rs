//! How a chain gets the world's answers, the system prompt and the tools offered at each step.

use super::*;

#[tokio::test]
async fn a_chain_gets_the_world_s_answers_and_ends_with_the_text() {
    let model = Scripted::new(|req| match tool_results(req).len() {
        0 => vec![calls(vec![(
            "x_haexmail_find_messages",
            json!({ "from": "anna" }),
        )])],
        1 => vec![calls(vec![(
            "x_haexmail_get_message",
            json!({ "id": "msg-anna-2" }),
        )])],
        _ => vec![StreamChunk::Delta {
            content: "Anna fragt nach Donnerstag.".to_owned(),
            reasoning: None,
        }],
    });
    let runs = run_everyday(
        &model,
        "m",
        true,
        &one_request("Lies mir die letzte Mail von Anna vor."),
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
    assert_eq!(trace.end, End::Answer);
    assert_eq!(trace.calls.len(), 2);
    assert!(trace.calls.iter().all(|c| c.ending == CallEnding::Ran));
    assert!(trace.calls[1]
        .result
        .as_ref()
        .unwrap()
        .content
        .contains("Café am Markt"));
    assert_eq!(trace.text, "Anna fragt nach Donnerstag.");
    let seen = model.seen.lock().unwrap();
    assert!(tool_results(&seen[1])[0].contains("msg-anna-2"));
}

#[tokio::test]
async fn the_system_prompt_carries_the_fixed_clock_and_the_request_s_language() {
    let model = Scripted::new(|_| {
        vec![StreamChunk::Delta {
            content: "9:41".to_owned(),
            reasoning: None,
        }]
    });
    run_everyday(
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
    let prompt = seen[0].system_prompt.as_deref().unwrap();
    assert!(
        prompt.contains("Wednesday, 2026-03-18 09:41 (UTC+01:00)"),
        "{prompt}"
    );
    assert!(prompt.contains("Always reply in German"), "{prompt}");
}

#[tokio::test]
async fn a_search_widens_the_next_offer() {
    let model = Scripted::new(|req| match tool_results(req).len() {
        0 => vec![calls(vec![(
            "find_actions",
            json!({ "query": "Kontakt Telefonnummer" }),
        )])],
        _ => vec![StreamChunk::Delta {
            content: "ok".to_owned(),
            reasoning: None,
        }],
    });
    run_everyday(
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
    let seen = model.seen.lock().unwrap();
    let offered = |i: usize| seen[i].tools.iter().any(|t| t.name == "contacts_search");
    assert!(!offered(0));
    assert!(offered(1));
}

#[tokio::test]
async fn a_tool_the_request_called_stays_offered_after_another_search() {
    let model = Scripted::new(|req| match tool_results(req).len() {
        0 => vec![calls(vec![(
            "find_actions",
            json!({ "query": "Kontakt Telefonnummer" }),
        )])],
        1 => vec![calls(vec![("contacts_search", json!({ "query": "Anna" }))])],
        2 => vec![calls(vec![(
            "find_actions",
            json!({ "query": "Passwort" }),
        )])],
        _ => vec![StreamChunk::Delta {
            content: "ok".to_owned(),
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
    let second_search = runs[0].trace.calls[2].result.as_ref().unwrap();
    assert!(!second_search.content.contains("contacts_search"));
    let seen = model.seen.lock().unwrap();
    assert!(seen[3].tools.iter().any(|t| t.name == "contacts_search"));
}
