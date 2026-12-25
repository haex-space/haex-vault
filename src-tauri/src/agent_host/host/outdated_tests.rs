//! Outdated instructions and the `input` event (spec FR-012b, US2 scenario 12; contracts/protocol.md,
//! "Outdated instructions", rules 13 and 14).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::{json, Value};

use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::protocol::limits::STEP_TEXT_BYTES;
use crate::agent_host::testing::fake_agent::{big_text, ControlCall, Script};
use crate::agent_host::testing::harness::HostHarness;

/// A host with two controllers and one session that runs the script.
async fn session(script: Script) -> (HostHarness, String) {
    let host = HostHarness::new([script], 2, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    (host, id)
}

fn instruct(host: &HostHarness, from: usize, id: &str, text: &str, basis: u64) -> Value {
    host.send_command(
        from,
        MessageType::Instruction,
        Some(id),
        json!({ "text": text, "basis": basis }),
    );
    host.last_result(from)
}

fn latest(host: &HostHarness, id: &str) -> u64 {
    host.store.latest_seq(id).expect("the store")
}

fn events(host: &HostHarness, id: &str) -> Vec<(u64, String, Value)> {
    host.store
        .events_after(id, 0, u32::MAX)
        .expect("events")
        .into_iter()
        .map(|event| (event.seq, event.kind, event.body))
        .collect()
}

/// The number of the last event of `kind`.
fn last_of(host: &HostHarness, id: &str, kind: &str) -> u64 {
    events(host, id)
        .into_iter()
        .rev()
        .find(|(_, k, _)| k == kind)
        .map(|(seq, _, _)| seq)
        .expect("such an event")
}

fn key(host: &HostHarness, index: usize) -> String {
    URL_SAFE_NO_PAD.encode(host.controllers[index].key.0)
}

fn instructed(host: &HostHarness) -> Vec<String> {
    host.launcher
        .agent(0)
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            ControlCall::Instruct(text) => Some(text),
            _ => None,
        })
        .collect()
}

fn assert_outdated(result: &Value, since: u64) {
    assert_eq!(result["outcome"], "refused", "{result}");
    assert_eq!(result["reason"], "outdated", "{result}");
    assert_eq!(result["data"]["since"], since, "{result}");
}

#[tokio::test(start_paused = true)]
async fn an_instruction_written_before_another_controllers_instruction_is_outdated() {
    let (host, id) = session(Script::new().pause("end").finish()).await;
    let basis = latest(&host, &id);
    assert_eq!(
        instruct(&host, 1, &id, "use main", basis)["outcome"],
        "accepted"
    );
    let since = last_of(&host, &id, "input");

    assert_outdated(&instruct(&host, 0, &id, "use dev", basis), since);
    host.settle().await;
    assert_eq!(instructed(&host), ["use main"], "never reaches the agent");
    assert_eq!(host.log_outcomes("instruction"), ["accepted", "refused"]);

    // The refusal spent the nonce: the same command again is a replay.
    let again = host.command(
        MessageType::Instruction,
        Some(&id),
        json!({ "text": "use dev", "basis": basis }),
    );
    host.send_from(0, &again);
    assert_eq!(host.last_result(0)["reason"], "outdated");
    host.send_from(0, &again);
    assert_eq!(host.last_result(0)["reason"], "replay");

    // Written again with the basis the sender now knows, it goes through.
    let fresh = latest(&host, &id);
    assert_eq!(
        instruct(&host, 0, &id, "use dev", fresh)["outcome"],
        "accepted"
    );
    host.settle().await;
    assert_eq!(instructed(&host), ["use main", "use dev"]);
}

#[tokio::test(start_paused = true)]
async fn input_and_answers_at_the_machine_or_of_another_controller_make_it_outdated() {
    let script = Script::new()
        .ask("r1", "Which branch?")
        .ask("r2", "Run it?")
        .pause("end")
        .finish();
    let (host, id) = session(script).await;
    let agent = host.launcher.agent(0);

    let basis = latest(&host, &id);
    agent.typed_at_machine("look at the logs first");
    host.settle().await;
    let typed = last_of(&host, &id, "input");
    assert_outdated(&instruct(&host, 0, &id, "go", basis), typed);

    let basis = latest(&host, &id);
    agent.answered_at_machine("r1");
    host.settle().await;
    let answered = last_of(&host, &id, "answered");
    assert_outdated(&instruct(&host, 0, &id, "go", basis), answered);

    let basis = latest(&host, &id);
    host.send_command(
        1,
        MessageType::Answer,
        Some(&id),
        json!({ "requestId": "r2", "text": "yes" }),
    );
    assert_eq!(host.last_result(1)["outcome"], "accepted");
    let answered = last_of(&host, &id, "answered");
    assert_outdated(&instruct(&host, 0, &id, "go", basis), answered);

    host.settle().await;
    assert!(instructed(&host).is_empty());
}

#[tokio::test(start_paused = true)]
async fn agent_output_and_the_senders_own_input_do_not_make_it_outdated() {
    let script = Script::new()
        .ask("r1", "Which branch?")
        .pause("work")
        .text("looking")
        .tool_call("read_file", "src/lib.rs")
        .pause("end")
        .finish();
    let (host, id) = session(script).await;
    let basis = latest(&host, &id);

    host.send_command(
        0,
        MessageType::Answer,
        Some(&id),
        json!({ "requestId": "r1", "text": "main" }),
    );
    assert_eq!(host.last_result(0)["outcome"], "accepted");
    assert_eq!(
        instruct(&host, 0, &id, "first", basis)["outcome"],
        "accepted"
    );
    host.launcher.agent(0).release("work");
    host.settle().await;
    assert!(
        latest(&host, &id) > basis + 3,
        "steps, state and the own input came after the basis"
    );

    assert_eq!(
        instruct(&host, 0, &id, "second", basis)["outcome"],
        "accepted"
    );
    host.settle().await;
    assert_eq!(instructed(&host), ["first", "second"]);
}

#[tokio::test(start_paused = true)]
async fn a_basis_beyond_the_latest_event_or_none_is_refused() {
    let (host, id) = session(Script::new().pause("end").finish()).await;
    let beyond = latest(&host, &id) + 1;

    assert_eq!(
        instruct(&host, 0, &id, "go", beyond)["reason"],
        "rangeBeyondLatest"
    );
    host.send_command(
        0,
        MessageType::Instruction,
        Some(&id),
        json!({ "text": "go" }),
    );
    assert_eq!(host.last_result(0)["reason"], "malformed");
    host.settle().await;
    assert!(instructed(&host).is_empty());
}

#[tokio::test(start_paused = true)]
async fn interrupt_and_stop_are_never_outdated() {
    let (host, id) = session(Script::new().pause("end").finish()).await;
    let basis = latest(&host, &id);
    instruct(&host, 1, &id, "use main", basis);
    host.launcher.agent(0).typed_at_machine("wait");
    host.settle().await;

    for kind in [MessageType::Interrupt, MessageType::Stop] {
        host.send_command(0, kind, Some(&id), json!({}));
        assert_eq!(host.last_result(0)["outcome"], "accepted", "{kind:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn each_accepted_instruction_and_interrupt_and_each_input_line_appends_one_input_event() {
    let script = Script::new()
        .ask("r1", "Which branch?")
        .pause("end")
        .finish();
    let (host, id) = session(script).await;
    let agent = host.launcher.agent(0);

    instruct(&host, 0, &id, "use main", latest(&host, &id));
    let (_, kind, body) = events(&host, &id).pop().expect("an event");
    assert_eq!(kind, "input");
    assert_eq!(
        body,
        json!({
            "by": key(&host, 0), "kind": "instruction", "text": "use main",
            "outputId": null, "truncated": false,
        })
    );

    // An interrupt's input comes before the closed events of the requests it closes.
    host.send_command(1, MessageType::Interrupt, Some(&id), json!({}));
    let tail: Vec<(String, Value)> = events(&host, &id)
        .into_iter()
        .rev()
        .take(3)
        .rev()
        .map(|(_, kind, body)| (kind, body))
        .collect();
    assert_eq!(tail[0].0, "input");
    assert_eq!(tail[0].1["by"], key(&host, 1));
    assert_eq!(tail[0].1["kind"], "interrupt");
    assert_eq!(
        tail[1],
        (
            "closed".to_owned(),
            json!({ "requestId": "r1", "reason": "interrupted" })
        )
    );
    assert_eq!(tail[2].0, "state");
    host.settle().await;

    // Text typed at the machine, shortened as a step's text is, with the whole as an output.
    let long = big_text(STEP_TEXT_BYTES + 100);
    agent.typed_at_machine(&long);
    host.settle().await;
    let (_, kind, body) = events(&host, &id).pop().expect("an event");
    assert_eq!(kind, "input");
    assert_eq!(body["by"], "machine");
    assert_eq!(body["kind"], "instruction");
    assert_eq!(body["truncated"], true);
    let shown = body["text"].as_str().expect("text");
    assert!(shown.len() <= STEP_TEXT_BYTES && long.starts_with(shown));
    let output_id = body["outputId"].as_str().expect("an output");
    let whole = host
        .store
        .transaction(|tx| tx.output_data(&id, output_id))
        .expect("the output");
    assert_eq!(whole, long.as_bytes());
}

#[tokio::test(start_paused = true)]
async fn the_input_of_a_cancelled_instruction_stays_and_counts() {
    let (host, id) = session(Script::new().pause("end").finish()).await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    let basis = latest(&host, &id);
    instruct(&host, 0, &id, "a", basis);
    instruct(&host, 0, &id, "b", basis);
    let input_b = last_of(&host, &id, "input");
    host.settle().await;
    host.send_command(0, MessageType::Interrupt, Some(&id), json!({}));
    host.settle().await;
    assert_eq!(
        host.log_outcomes("instruction"),
        ["accepted-pending", "cancelled"]
    );

    let inputs = events(&host, &id)
        .into_iter()
        .filter(|(_, kind, _)| kind == "input")
        .count();
    assert_eq!(inputs, 3, "a, b and the interrupt");
    let first_input = events(&host, &id)
        .into_iter()
        .find(|(_, kind, _)| kind == "input")
        .map(|(seq, _, _)| seq)
        .expect("an input");
    assert!(first_input < input_b);
    assert_outdated(&instruct(&host, 1, &id, "c", basis), first_input);
    agent.release_calls();
}
