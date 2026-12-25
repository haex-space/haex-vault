//! The answer at the machine (spec FR-012a, US2 scenarios 10 and 11; contracts/protocol.md,
//! "Delivery to the agent", rule 12).

use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::{json, Value};

use crate::agent_host::host::control_queue::{Call, Job};
use crate::agent_host::host::log::{self, LogOutcome};
use crate::agent_host::host::request_store::RequestState;
use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::testing::fake_agent::{ControlCall, Script};
use crate::agent_host::testing::harness::HostHarness;

/// A host whose one session asks `r1` and then waits at a pause.
async fn asking() -> (HostHarness, String) {
    let script = Script::new()
        .ask("r1", "Which branch?")
        .pause("end")
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    (host, id)
}

fn answer(host: &HostHarness, id: &str, request: &str) -> Value {
    host.send_command(
        0,
        MessageType::Answer,
        Some(id),
        json!({ "requestId": request, "text": "main" }),
    );
    host.last_result(0)
}

fn instruct(host: &HostHarness, id: &str, text: &str) -> Value {
    host.send_command(
        0,
        MessageType::Instruction,
        Some(id),
        json!({ "text": text, "basis": 0 }),
    );
    host.last_result(0)
}

fn events(host: &HostHarness, id: &str) -> Vec<(String, Value)> {
    host.store
        .events_after(id, 0, u32::MAX)
        .expect("events")
        .into_iter()
        .map(|event| (event.kind, event.body))
        .collect()
}

/// The `by` of each `answered` event of `request`, in order.
fn answered_by(host: &HostHarness, id: &str, request: &str) -> Vec<String> {
    events(host, id)
        .into_iter()
        .filter(|(kind, body)| kind == "answered" && body["requestId"] == request)
        .map(|(_, body)| body["by"].as_str().expect("a by").to_owned())
        .collect()
}

fn controller(host: &HostHarness) -> String {
    URL_SAFE_NO_PAD.encode(host.controllers[0].key.0)
}

fn closed(host: &HostHarness, id: &str) -> usize {
    events(host, id)
        .iter()
        .filter(|(kind, _)| kind == "closed")
        .count()
}

fn session_state(host: &HostHarness, id: &str) -> String {
    host.store
        .transaction(|tx| tx.session(id))
        .expect("the store")
        .expect("the session")
        .state
}

fn request_state(host: &HostHarness, id: &str, request: &str) -> Option<RequestState> {
    host.store
        .transaction(|tx| tx.request_state(id, request))
        .expect("the store")
}

fn last(host: &HostHarness, id: &str) -> (String, Value) {
    events(host, id).pop().expect("an event")
}

#[tokio::test(start_paused = true)]
async fn an_open_request_answered_at_the_machine_is_answered_by_the_machine() {
    let (host, id) = asking().await;
    assert_eq!(session_state(&host, &id), "waiting");

    host.launcher.agent(0).answered_at_machine("r1");
    host.settle().await;

    let tail: Vec<_> = events(&host, &id).into_iter().rev().take(2).rev().collect();
    assert_eq!(
        tail,
        [
            (
                "answered".to_owned(),
                json!({ "requestId": "r1", "by": "machine" })
            ),
            (
                "state".to_owned(),
                json!({ "state": "running", "reason": null })
            ),
        ]
    );
    assert_eq!(session_state(&host, &id), "running");
    assert_eq!(
        request_state(&host, &id, "r1"),
        Some(RequestState::Answered)
    );

    // A later answer of a controller is too late, and nothing reaches the agent.
    assert_eq!(answer(&host, &id, "r1")["reason"], "alreadyAnswered");
    host.settle().await;
    assert!(host.launcher.agent(0).calls().is_empty());

    // A second line for the same request is no answer any more.
    host.launcher.agent(0).answered_at_machine("r1");
    host.settle().await;
    let (kind, body) = last(&host, &id);
    assert_eq!((kind.as_str(), &body["kind"]), ("step", &json!("raw")));
    assert_eq!(answered_by(&host, &id, "r1"), ["machine"]);
}

#[tokio::test(start_paused = true)]
async fn a_queued_answer_is_cancelled_by_the_answer_at_the_machine_and_never_reaches_the_agent() {
    let (host, id) = asking().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    assert_eq!(instruct(&host, &id, "slow")["outcome"], "accepted");
    host.settle().await;
    assert_eq!(answer(&host, &id, "r1")["outcome"], "accepted");
    host.settle().await;

    agent.answered_at_machine("r1");
    host.settle().await;

    assert_eq!(host.log_outcomes("answer"), ["cancelled"]);
    assert_eq!(
        answered_by(&host, &id, "r1"),
        [controller(&host), "machine".to_owned()],
        "a controller takes the last answered of a request"
    );
    assert_eq!(closed(&host, &id), 0, "the request stays answered");
    assert_eq!(
        request_state(&host, &id, "r1"),
        Some(RequestState::Answered)
    );

    agent.release_calls();
    host.settle().await;
    assert_eq!(agent.calls(), [ControlCall::Instruct("slow".into())]);
    assert_eq!(host.log_outcomes("instruction"), ["accepted"]);
    assert_eq!(session_state(&host, &id), "running");
}

#[tokio::test(start_paused = true)]
async fn a_queued_answer_whose_cancellation_cannot_be_written_is_cancelled_by_the_end() {
    let (host, id) = asking().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    assert_eq!(instruct(&host, &id, "slow")["outcome"], "accepted");
    host.settle().await;
    assert_eq!(answer(&host, &id, "r1")["outcome"], "accepted");
    host.settle().await;

    host.store.refuse_writes(true);
    agent.answered_at_machine("r1");
    host.settle().await;
    host.store.refuse_writes(false);
    host.tick().await.expect("the probe commits");
    agent.release_calls();
    host.settle().await;

    assert_eq!(host.log_outcomes("answer"), ["cancelled"]);
    assert_eq!(session_state(&host, &id), "error");
    assert!(!agent
        .calls()
        .iter()
        .any(|call| matches!(call, ControlCall::Answer { .. })));
}

#[tokio::test(start_paused = true)]
async fn an_answer_at_the_machine_while_the_answer_is_delivered_leaves_the_request_to_the_machine()
{
    let (host, id) = asking().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    assert_eq!(answer(&host, &id, "r1")["outcome"], "accepted");
    host.settle().await;
    assert_eq!(agent.calls_in_flight(), 1, "the answer is with the agent");

    agent.answered_at_machine("r1");
    host.settle().await;
    assert_eq!(
        answered_by(&host, &id, "r1"),
        [controller(&host), "machine".to_owned()]
    );
    assert_eq!(host.log_outcomes("answer"), ["accepted-pending"]);

    // The agent refuses the answer it got second.
    agent.release_calls();
    host.settle().await;
    assert_eq!(host.log_outcomes("answer"), ["cancelled"]);
    assert_eq!(
        answered_by(&host, &id, "r1"),
        [controller(&host), "machine".to_owned()],
        "the refusal adds no second answer by the machine"
    );
    assert_eq!(closed(&host, &id), 0);
    assert_eq!(
        request_state(&host, &id, "r1"),
        Some(RequestState::Answered)
    );
    assert_eq!(
        session_state(&host, &id),
        "running",
        "not agentControlFailed"
    );
}

#[tokio::test(start_paused = true)]
async fn an_answer_the_agent_refuses_as_already_answered_is_cancelled_and_the_session_goes_on() {
    let (host, id) = asking().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    answer(&host, &id, "r1");
    host.settle().await;

    // The adapter's `answered` line has not come yet: only the control call tells.
    agent.answered_at_machine_unseen("r1");
    agent.release_calls();
    host.settle().await;

    assert_eq!(host.log_outcomes("answer"), ["cancelled"]);
    assert_eq!(
        answered_by(&host, &id, "r1"),
        [controller(&host), "machine".to_owned()]
    );
    assert_eq!(closed(&host, &id), 0);
    assert_eq!(
        request_state(&host, &id, "r1"),
        Some(RequestState::Answered)
    );
    assert_eq!(session_state(&host, &id), "running");
    assert!(agent.calls().is_empty());

    // The line that comes late is no answer any more.
    agent.answered_at_machine("r1");
    host.settle().await;
    assert_eq!(last(&host, &id).1["kind"], "raw");
    assert_eq!(answered_by(&host, &id, "r1").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_refusal_as_already_answered_that_cannot_be_written_is_written_after_the_probe() {
    let (host, id) = asking().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    answer(&host, &id, "r1");
    host.settle().await;

    agent.answered_at_machine_unseen("r1");
    host.store.refuse_writes(true);
    agent.release_calls();
    host.settle().await;
    host.store.refuse_writes(false);
    assert_eq!(host.log_outcomes("answer"), ["accepted-pending"]);
    assert_eq!(answered_by(&host, &id, "r1"), [controller(&host)]);

    host.tick().await.expect("the probe commits");

    assert_eq!(host.log_outcomes("answer"), ["cancelled"]);
    assert_eq!(
        answered_by(&host, &id, "r1"),
        [controller(&host), "machine".to_owned()]
    );
    assert_eq!(closed(&host, &id), 0);
    assert_eq!(session_state(&host, &id), "running");
    host.tick().await.expect("the next tick");
    assert_eq!(answered_by(&host, &id, "r1").len(), 2, "written once");
}

#[tokio::test(start_paused = true)]
async fn a_machine_answer_waits_for_an_accepted_answer_to_reach_its_queue() {
    let (host, id) = asking().await;
    // The intake between the commit of an `answer` and its hand-over to the queue.
    let order = host.store.command_order();
    let log_id = host
        .store
        .transaction(|tx| {
            host.sessions
                .answer_request(tx, &id, "r1", &host.controllers[0].key, host.clock.now())?
                .expect("an open request");
            log::record(
                tx,
                host.clock.now(),
                &host.controllers[0].key,
                Some(&id),
                "answer",
                LogOutcome::AcceptedPending,
                None,
            )
        })
        .expect("the store");
    let (sessions, session) = (host.sessions.clone(), id.clone());
    let line = std::thread::spawn(move || sessions.record_machine_answer(&session, "r1"));
    std::thread::sleep(Duration::from_millis(50));
    host.sessions.deliver(
        &id,
        Job {
            log_id,
            call: Call::Answer {
                request_id: "r1".into(),
                text: "main".into(),
            },
        },
    );
    drop(order);
    line.join().expect("the thread").expect("the line is taken");
    host.settle().await;

    assert_eq!(host.log_outcomes("answer"), ["cancelled"]);
    assert_eq!(
        answered_by(&host, &id, "r1").last().map(String::as_str),
        Some("machine")
    );
    assert!(host.launcher.agent(0).calls().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_answered_line_for_a_delivered_unknown_or_closed_request_is_a_raw_step() {
    let script = Script::new()
        .ask("r1", "Which branch?")
        .pause("next")
        .ask("r2", "Run it?")
        .pause("end")
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    let agent = host.launcher.agent(0);

    // Delivered: the agent took the controller's answer.
    answer(&host, &id, "r1");
    host.settle().await;
    assert_eq!(host.log_outcomes("answer"), ["accepted"]);
    agent.answered_at_machine("r1");
    host.settle().await;
    let (kind, body) = last(&host, &id);
    assert_eq!((kind.as_str(), &body["kind"]), ("step", &json!("raw")));
    assert!(
        body["text"].as_str().expect("text").contains("r1"),
        "{body}"
    );

    // Unknown.
    agent.answered_at_machine("r9");
    host.settle().await;
    let (kind, body) = last(&host, &id);
    assert_eq!((kind.as_str(), &body["kind"]), ("step", &json!("raw")));
    assert!(
        body["text"].as_str().expect("text").contains("r9"),
        "{body}"
    );

    // Closed by an interrupt.
    agent.release("next");
    host.settle().await;
    host.send_command(0, MessageType::Interrupt, Some(&id), json!({}));
    host.settle().await;
    assert_eq!(request_state(&host, &id, "r2"), Some(RequestState::Closed));
    agent.answered_at_machine("r2");
    host.settle().await;
    let (kind, body) = last(&host, &id);
    assert_eq!((kind.as_str(), &body["kind"]), ("step", &json!("raw")));
    assert_eq!(request_state(&host, &id, "r2"), Some(RequestState::Closed));

    assert_eq!(answered_by(&host, &id, "r1"), [controller(&host)]);
    assert!(answered_by(&host, &id, "r2").is_empty());
    assert_eq!(session_state(&host, &id), "running");
}
