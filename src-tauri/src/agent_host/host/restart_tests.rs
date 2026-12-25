//! User story 4, restart (tasks T045): what a host keeps and ends when it opens its store again.

use serde_json::{json, Value};

use crate::agent_host::host::commands::Received;
use crate::agent_host::host::store::StoredEvent;
use crate::agent_host::protocol::envelope::{MessageType, Reason};
use crate::agent_host::testing::controller_rig::ControllerRig;
use crate::agent_host::testing::fake_agent::Script;
use crate::agent_host::testing::harness::HostHarness;

fn events(host: &HostHarness, id: &str) -> Vec<StoredEvent> {
    host.store
        .events_after(id, 0, u32::MAX)
        .expect("the events")
}

fn session_state(host: &HostHarness, id: &str) -> (String, Option<String>) {
    let row = host
        .store
        .transaction(|tx| tx.session(id))
        .expect("the store")
        .expect("the session");
    (row.state, row.state_reason)
}

fn error_restarted() -> (String, Option<String>) {
    ("error".to_owned(), Some("hostRestarted".to_owned()))
}

#[tokio::test(start_paused = true)]
async fn every_event_survives_and_the_session_ends_with_the_next_number() {
    let host = HostHarness::new([Script::new().text("one").pause("p").finish()], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    let before = events(&host, &id);
    assert_eq!(before.len(), 2);

    let host = host.restart([]);

    let after = events(&host, &id);
    assert_eq!(after[..2], before[..], "nothing earlier changed");
    assert_eq!(after.len(), 3);
    assert_eq!(
        after[2].seq, 3,
        "the sequence goes on without a gap or reuse"
    );
    assert_eq!(
        after[2].body,
        json!({ "state": "error", "reason": "hostRestarted" })
    );
    assert_eq!(session_state(&host, &id), error_restarted());
    // A session of the new run starts at 1 and the old one stays ended.
    let other = host.create_session("new");
    assert_eq!(events(&host, &other)[0].seq, 1);
    assert_eq!(session_state(&host, &id), error_restarted());
}

#[tokio::test(start_paused = true)]
async fn open_requests_close_and_a_returning_controller_learns_it_through_history() {
    let host = HostHarness::new([Script::new().ask("r1", "Which?").finish()], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    rig.exchange(&host).await;
    rig.disconnect();

    let host = host.restart([]);
    host.deliver().await;
    host.advance(1).await;
    rig.connect(&host, host.clock.now()).await.expect("back");

    let kinds: Vec<&str> = rig
        .view
        .events(&id)
        .iter()
        .map(|e| e.kind.as_str())
        .collect();
    assert_eq!(kinds, ["created", "request", "state", "closed", "state"]);
    let view = rig.view.events(&id);
    assert_eq!(
        view[3].body,
        json!({ "requestId": "r1", "reason": "hostRestarted" })
    );
    assert_eq!(view[4].body["reason"], "hostRestarted");
}

#[tokio::test(start_paused = true)]
async fn a_used_nonce_is_still_refused_after_the_restart() {
    let host = HostHarness::new([], 1, 4);
    let list = host.command(MessageType::List, None, json!({ "limit": 5 }));
    assert!(matches!(
        host.send_from(0, &list),
        Received::Answered { reason: None, .. }
    ));

    let host = host.restart([]);
    assert!(matches!(
        host.send_from(0, &list),
        Received::Answered {
            reason: Some(Reason::Replay),
            ..
        }
    ));
}

fn send(host: &HostHarness, kind: MessageType, id: &str, body: Value) {
    host.send_command(0, kind, Some(id), body);
    assert_eq!(host.last_result(0)["outcome"], "accepted");
}

#[tokio::test(start_paused = true)]
async fn commands_on_their_way_to_the_agent_are_uncertain_and_never_delivered_again() {
    let host = HostHarness::new(
        [Script::new().ask("r1", "Which?").pause("p").finish()],
        1,
        4,
    );
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    // One call runs (the answer, held by the agent) and two instructions wait behind it.
    send(
        &host,
        MessageType::Answer,
        &id,
        json!({ "requestId": "r1", "text": "a" }),
    );
    host.settle().await;
    assert_eq!(agent.calls_in_flight(), 1);
    send(
        &host,
        MessageType::Instruction,
        &id,
        json!({ "text": "one", "basis": 0 }),
    );
    send(
        &host,
        MessageType::Instruction,
        &id,
        json!({ "text": "two", "basis": 0 }),
    );

    let host = host.restart([]);
    agent.release_calls();
    host.settle().await;

    assert_eq!(host.log_outcomes("answer"), ["delivery-uncertain"]);
    assert_eq!(
        host.log_outcomes("instruction"),
        ["delivery-uncertain", "delivery-uncertain"]
    );
    assert_eq!(session_state(&host, &id), error_restarted());
    assert_eq!(
        agent.calls().len(),
        1,
        "only the call that was running reached the agent"
    );
    assert!(
        host.launcher.specs().is_empty(),
        "no agent was started again"
    );
    // A command for the ended session finds no agent.
    host.send_command(
        0,
        MessageType::Instruction,
        Some(&id),
        json!({ "text": "x", "basis": 0 }),
    );
    assert_eq!(host.last_result(0)["reason"], "notOpen");
}
