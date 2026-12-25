use serde_json::{json, Value};

use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::protocol::limits::CONTROL_QUEUE_LEN;
use crate::agent_host::testing::fake_agent::{ControlCall, Script};
use crate::agent_host::testing::harness::HostHarness;

fn instruct(host: &HostHarness, id: &str, text: &str) -> Value {
    host.send_command(
        0,
        MessageType::Instruction,
        Some(id),
        json!({ "text": text, "basis": 0 }),
    );
    host.last_result(0)
}

fn command(host: &HostHarness, kind: MessageType, id: &str) -> Value {
    host.send_command(0, kind, Some(id), json!({}));
    host.last_result(0)
}

fn instructed(calls: &[ControlCall]) -> Vec<&str> {
    calls
        .iter()
        .filter_map(|call| match call {
            ControlCall::Instruct(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// A host with one session whose agent waits at a pause until the test is done with it.
async fn waiting_session() -> (HostHarness, String) {
    let host = HostHarness::new([Script::new().pause("end").finish()], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    (host, id)
}

fn session_state(host: &HostHarness, id: &str) -> (String, Option<String>) {
    let row = host
        .store
        .transaction(|tx| tx.session(id))
        .expect("the store")
        .expect("the session");
    (row.state, row.state_reason)
}

#[tokio::test(start_paused = true)]
async fn instructions_reach_the_agent_one_at_a_time_in_the_order_accepted() {
    let (host, id) = waiting_session().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();

    // The intake goes on accepting while the agent does not take the first call.
    for text in ["a", "b", "c"] {
        assert_eq!(instruct(&host, &id, text)["outcome"], "accepted");
    }
    host.settle().await;
    assert_eq!(agent.calls_in_flight(), 1, "one call at a time");
    assert_eq!(
        host.log_outcomes("instruction"),
        ["accepted-pending", "accepted-pending", "accepted-pending"]
    );

    agent.release_calls();
    host.settle().await;
    assert_eq!(instructed(&agent.calls()), ["a", "b", "c"]);
    assert_eq!(
        host.log_outcomes("instruction"),
        ["accepted", "accepted", "accepted"]
    );
}

#[tokio::test(start_paused = true)]
async fn an_interrupt_overtakes_a_running_call_and_cancels_what_waits() {
    let (host, id) = waiting_session().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    for text in ["a", "b", "c"] {
        instruct(&host, &id, text);
    }
    host.settle().await;

    assert_eq!(
        command(&host, MessageType::Interrupt, &id)["outcome"],
        "accepted"
    );
    host.settle().await;
    assert_eq!(
        agent.calls(),
        [ControlCall::Interrupt],
        "delivered while `a` is still with the agent"
    );
    assert_eq!(
        host.log_outcomes("instruction"),
        ["accepted-pending", "cancelled", "cancelled"]
    );
    assert_eq!(host.log_outcomes("interrupt"), ["accepted"]);

    // A command accepted after the interrupt queues as usual.
    instruct(&host, &id, "d");
    agent.release_calls();
    host.settle().await;
    assert_eq!(instructed(&agent.calls()), ["a", "d"]);
    assert_eq!(
        host.log_outcomes("instruction"),
        ["accepted", "cancelled", "cancelled", "accepted"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_answer_closes_its_request() {
    let script = Script::new()
        .ask("r1", "Which branch?")
        .pause("end")
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    instruct(&host, &id, "first");
    host.send_command(
        0,
        MessageType::Answer,
        Some(&id),
        json!({ "requestId": "r1", "text": "main" }),
    );
    host.settle().await;

    command(&host, MessageType::Interrupt, &id);
    host.settle().await;

    let events = host.store.events_after(&id, 0, u32::MAX).expect("events");
    // After `created`, `request`, `state` and the `input` of the instruction.
    let tail: Vec<(&str, &Value)> = events[4..]
        .iter()
        .map(|e| (e.kind.as_str(), &e.body))
        .collect();
    assert_eq!(tail[0].0, "answered");
    assert_eq!(tail[1].1["state"], "running");
    assert_eq!(
        tail.last().copied(),
        Some((
            "closed",
            &json!({ "requestId": "r1", "reason": "interrupted" })
        )),
        "the agent never got the answer"
    );
    assert_eq!(host.log_outcomes("answer"), ["cancelled"]);
    // The request is closed now: a new answer is refused.
    host.send_command(
        0,
        MessageType::Answer,
        Some(&id),
        json!({ "requestId": "r1", "text": "main" }),
    );
    assert_eq!(host.last_result(0)["reason"], "notOpen");
}

#[tokio::test(start_paused = true)]
async fn a_full_queue_refuses_with_limit_reached_but_interrupt_still_goes() {
    let (host, id) = waiting_session().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    for n in 0..CONTROL_QUEUE_LEN {
        assert_eq!(instruct(&host, &id, &n.to_string())["outcome"], "accepted");
        host.settle().await;
    }

    let refused = instruct(&host, &id, "one too many");
    assert_eq!(refused["outcome"], "refused");
    assert_eq!(refused["reason"], "limitReached");
    assert_eq!(
        host.log_outcomes("instruction").last().map(String::as_str),
        Some("refused")
    );
    assert_eq!(
        command(&host, MessageType::Interrupt, &id)["outcome"],
        "accepted"
    );
}

#[tokio::test(start_paused = true)]
async fn after_stop_the_session_takes_no_more_commands_and_ends_stopped() {
    let (host, id) = waiting_session().await;

    assert_eq!(
        command(&host, MessageType::Stop, &id)["outcome"],
        "accepted"
    );
    for kind in [MessageType::Interrupt, MessageType::Stop] {
        assert_eq!(command(&host, kind, &id)["reason"], "notOpen");
    }
    assert_eq!(instruct(&host, &id, "late")["reason"], "notOpen");
    host.settle().await;

    assert_eq!(
        session_state(&host, &id),
        ("done".to_owned(), Some("stopped".to_owned()))
    );
    assert_eq!(host.log_outcomes("stop"), ["accepted", "refused"]);
    assert_eq!(instruct(&host, &id, "later")["reason"], "notOpen");
}

#[tokio::test(start_paused = true)]
async fn a_failing_call_ends_the_session_and_cancels_what_waits() {
    let (host, id) = waiting_session().await;
    let agent = host.launcher.agent(0);
    agent.fail_next_call();
    instruct(&host, &id, "a");
    instruct(&host, &id, "b");
    host.settle().await;

    assert_eq!(
        host.log_outcomes("instruction"),
        ["delivery-uncertain", "cancelled"]
    );
    assert_eq!(
        session_state(&host, &id),
        ("error".to_owned(), Some("agentControlFailed".to_owned()))
    );
    assert_eq!(
        agent.calls(),
        [ControlCall::Stop],
        "told to stop, nothing retried"
    );
    let last = host
        .store
        .events_after(&id, 0, u32::MAX)
        .expect("events")
        .pop()
        .expect("an event");
    assert_eq!(last.body["reason"], "agentControlFailed");
}

#[tokio::test(start_paused = true)]
async fn a_call_that_fails_after_a_stop_was_delivered_does_not_end_the_session_in_error() {
    let script = Script::new().ask("r1", "Which branch?").finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    host.send_command(
        0,
        MessageType::Answer,
        Some(&id),
        json!({ "requestId": "r1", "text": "main" }),
    );
    host.settle().await;

    command(&host, MessageType::Stop, &id);
    host.settle().await;
    // The held answer now meets a stopped agent and fails.
    agent.release_calls();
    host.settle().await;

    assert_eq!(host.log_outcomes("answer"), ["delivery-uncertain"]);
    assert_eq!(
        session_state(&host, &id),
        ("done".to_owned(), Some("stopped".to_owned()))
    );
}

#[tokio::test(start_paused = true)]
async fn the_end_of_the_session_cancels_what_waits() {
    let (host, id) = waiting_session().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    instruct(&host, &id, "a");
    instruct(&host, &id, "b");
    host.settle().await;

    agent.release("end");
    host.settle().await;
    assert_eq!(session_state(&host, &id).0, "done");
    agent.release_calls();
    host.settle().await;
    assert_eq!(host.log_outcomes("instruction"), ["accepted", "cancelled"]);
}

#[tokio::test(start_paused = true)]
async fn a_slow_agent_does_not_delay_another_session() {
    let host = HostHarness::new(
        [
            Script::new().pause("end").finish(),
            Script::new().pause("end").finish(),
        ],
        1,
        4,
    );
    let (slow, _a) = host.start_session("slow").await;
    let (quick, _b) = host.start_session("quick").await;
    host.settle().await;
    host.launcher.agent(0).hold_calls();

    instruct(&host, &slow, "wait");
    instruct(&host, &quick, "go");
    host.settle().await;

    assert_eq!(instructed(&host.launcher.agent(1).calls()), ["go"]);
    assert!(host.launcher.agent(0).calls().is_empty());
}
