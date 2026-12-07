//! That the guard refuses no call of an expected chain.

use super::*;

/// Concrete arguments for an expected call: the ids of `fromResult` from the messages the previous
/// answer listed, the first alternative of `anyOf`; a relative day is left out (it names no id).
#[test]
fn the_guard_refuses_no_call_of_an_expected_chain() {
    // Research R6: every expected chain, played on the fixture world, passes the guard.
    let world = embedded_world();
    let mail = embedded_mail_tools();
    let names = MailNames::of(&mail);
    let registry = app_registry(&embedded_tools(), &mail, Profile::Desktop);
    let registry = registry.lock().unwrap();
    let mut checked = 0;
    for request in embedded_set().requests {
        let Expectation::Calls(chains) = &request.expect else {
            continue;
        };
        for chain in chains {
            let mut history = vec![ChatMessage {
                role: ChatRole::User,
                content: request.text.clone(),
                attachments: Vec::new(),
            }];
            let mut previous = Value::Null;
            for expected in chain {
                if expected
                    .args
                    .values()
                    .any(|m| matches!(m, ArgMatch::FromResult { .. }))
                {
                    let found = previous["messages"].as_array().map_or(0, Vec::len);
                    assert!(found > 0, "{}: no ids to take", request.id);
                }
                let tool = registry
                    .get(names.in_app(&expected.tool))
                    .expect("a registered tool");
                let args = with_required(
                    concrete_args(&expected.args, &previous, &world),
                    &tool.input_schema(),
                );
                let refusal = turn_away(&args, tool.as_ref(), &seen_text(&history), &registry, &[]);
                assert_eq!(refusal, None, "{} {} {args}", request.id, expected.tool);
                checked += 1;
                let answer = world.answer(&expected.tool, &args);
                previous = serde_json::from_str(&answer.content).unwrap_or(Value::Null);
                history.push(ChatMessage {
                    role: ChatRole::ToolResult {
                        call_id: String::new(),
                        content: answer.content,
                        is_error: answer.is_error,
                    },
                    content: String::new(),
                    attachments: Vec::new(),
                });
            }
        }
    }
    assert!(checked > 30, "{checked} calls checked");
}
