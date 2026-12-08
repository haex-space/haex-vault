//! How a search for actions extends or replaces the offer the model sees on the following requests.

use super::*;

#[tokio::test]
async fn the_first_request_offers_the_same_core_whatever_is_registered() {
    let chat_state = ChatState::new();
    registry_with_search(&chat_state);
    for index in 0..50 {
        register_action(
            &chat_state,
            hidden_action(&format!("extra_{index}"), &format!("extra.item{index}")),
        );
    }
    let (mut turn, requests) = start_turn_with_steps(chat_state, vec![final_answer()]).await;
    (&mut turn.handle).await.unwrap();
    let first = requests.lock().unwrap()[0].clone();
    let mut names = tool_names(&first);
    names.sort_unstable();
    // `run_command` is not an action: it stays offered, outside the action limit.
    assert_eq!(names, ["find_actions", "run_command", "wm_state_get"]);
}

#[tokio::test]
async fn what_find_actions_finds_is_offered_next_and_a_tool_the_turn_called_stays() {
    let chat_state = ChatState::new();
    registry_with_search(&chat_state);
    let mut events = attach_action_events(&chat_state);
    let steps = vec![
        vec![Ok(search_call("call-1", "shelf"))],
        vec![Ok(tool_call("call-2", "shelf_one"))],
        vec![Ok(search_call("call-3", "drawer"))],
        final_answer(),
    ];
    let (mut turn, requests) = start_turn_with_steps(chat_state, steps).await;

    // The found tool runs: the frontend sees its call.
    let payload = next_call(&mut events).await;
    assert_eq!(payload["actionId"], "shelf.one");
    answer(
        &turn.chat_state,
        &payload,
        ActionReply::Ok { result: json!({}) },
    );
    (&mut turn.handle).await.unwrap();

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(!tool_names(&requests[0]).contains(&"shelf_one"));
    assert!(tool_names(&requests[1]).contains(&"shelf_one"));
    assert!(!tool_names(&requests[1]).contains(&"drawer_two"));
    assert!(tool_names(&requests[3]).contains(&"drawer_two"));
    // The turn works with what `shelf_one` returned: a later search does not take it away (#840).
    assert!(tool_names(&requests[3]).contains(&"shelf_one"));
}

#[tokio::test]
async fn a_later_search_replaces_what_an_earlier_one_found_and_the_turn_never_called() {
    let chat_state = ChatState::new();
    registry_with_search(&chat_state);
    let steps = vec![
        vec![Ok(search_call("call-1", "shelf"))],
        vec![Ok(search_call("call-2", "drawer"))],
        final_answer(),
    ];
    let (mut turn, requests) = start_turn_with_steps(chat_state, steps).await;
    (&mut turn.handle).await.unwrap();

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(tool_names(&requests[1]).contains(&"shelf_one"));
    assert!(tool_names(&requests[2]).contains(&"drawer_two"));
    assert!(!tool_names(&requests[2]).contains(&"shelf_one"));
}

#[tokio::test]
async fn a_search_in_the_same_round_as_another_tool_still_extends_the_offer() {
    let chat_state = ChatState::new();
    registry_with_search(&chat_state);
    let mut events = attach_action_events(&chat_state);
    let round = StreamChunk::ToolCalls(vec![
        LlmToolCall {
            id: "call-1".into(),
            name: "find_actions".into(),
            input: json!({ "query": "shelf" }),
        },
        LlmToolCall {
            id: "call-2".into(),
            name: "wm_state_get".into(),
            input: json!({}),
        },
    ]);
    let steps = vec![vec![Ok(round)], final_answer()];
    let (mut turn, requests) = start_turn_with_steps(chat_state, steps).await;
    let payload = next_call(&mut events).await;
    answer(
        &turn.chat_state,
        &payload,
        ActionReply::Ok {
            result: json!({"windows": []}),
        },
    );
    (&mut turn.handle).await.unwrap();
    assert!(tool_names(&requests.lock().unwrap()[1]).contains(&"shelf_one"));
}
