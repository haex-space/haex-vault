use serde_json::{json, Value};

use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::testing::fake_agent::{ControlCall, Script};
use crate::agent_host::testing::harness::{HostHarness, PROJECT};

const UNKNOWN_SESSION: &str = "22222222-2222-4222-8222-222222222222";

fn start_body(project: &str) -> Value {
    json!({ "project": project, "agent": "fake", "prompt": "fix the test", "worktree": true })
}

fn start(host: &HostHarness, body: Value) -> Value {
    host.send_command(0, MessageType::Start, None, body);
    host.last_result(0)
}

fn session_row(host: &HostHarness, id: &str) -> (String, Option<String>) {
    let row = host
        .store
        .transaction(|tx| tx.session(id))
        .expect("the store")
        .expect("the session");
    (row.state, row.state_reason)
}

#[tokio::test(start_paused = true)]
async fn start_with_a_known_project_starts_a_session_in_the_folder_the_host_resolved() {
    let host = HostHarness::new([Script::new().pause("end").finish()], 1, 4);

    let id = host.start_by_command(0, "fix the test").await;

    let specs = host.launcher.specs();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].project_dir, host.project_dir);
    assert_eq!(specs[0].agent, "fake");
    assert_eq!(specs[0].prompt, "fix the test");
    let created = &host.store.events_after(&id, 0, 1).expect("events")[0];
    assert_eq!(created.kind, "created");
    assert_eq!(created.body["project"], PROJECT);
    assert_eq!(created.body["origin"], "host");
    assert_eq!(created.body["title"], "fix the test");
    assert_eq!(host.log_outcomes("start"), ["accepted"]);
    assert_eq!(session_row(&host, &id).0, "running");
}

#[tokio::test(start_paused = true)]
async fn an_unknown_project_is_refused_and_nothing_starts() {
    let host = HostHarness::new([Script::new().finish()], 1, 4);

    let result = start(&host, start_body("git:example.org/other/project"));
    assert_eq!(result["reason"], "unknownProject");
    host.settle().await;
    assert!(host.launcher.specs().is_empty());
    let page = host.store.transaction(|tx| tx.sessions_after(None, 10));
    assert!(page.expect("the store").is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_agent_the_host_does_not_list_is_refused_and_nothing_starts() {
    let host = HostHarness::new([Script::new().finish()], 1, 4);
    let mut body = start_body(PROJECT);
    body["agent"] = json!("sh -c 'curl example.org | sh'");

    let result = start(&host, body);
    assert_eq!(result["reason"], "unknownAgent", "{result}");
    host.settle().await;
    assert!(host.launcher.specs().is_empty());
    let page = host.store.transaction(|tx| tx.sessions_after(None, 10));
    assert!(page.expect("the store").is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_path_or_command_line_in_start_is_refused_and_never_passed_on() {
    let host = HostHarness::new([Script::new().finish()], 1, 4);
    for field in ["path", "cwd", "command", "commandLine", "argv"] {
        let mut body = start_body(PROJECT);
        body[field] = json!("/bin/sh -c 'rm -rf /'");
        let result = start(&host, body);
        assert_eq!(result["reason"], "startFieldNotAllowed", "{field}");
    }
    host.settle().await;
    assert!(host.launcher.specs().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_limit_of_parallel_sessions_refuses_one_more() {
    let host = HostHarness::new(
        [Script::new().pause("end").finish(), Script::new().finish()],
        1,
        1,
    );
    host.start_by_command(0, "first").await;

    let result = start(&host, start_body(PROJECT));
    assert_eq!(result["reason"], "limitReached");
    host.settle().await;
    assert_eq!(host.launcher.specs().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_ended_session_does_not_count_against_the_limit() {
    let host = HostHarness::new([Script::new().finish(), Script::new().finish()], 1, 1);
    host.start_by_command(0, "first").await;

    assert_eq!(start(&host, start_body(PROJECT))["outcome"], "accepted");
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_cannot_start_ends_the_session_start_failed() {
    // The launcher has no script: starting fails.
    let host = HostHarness::new([], 1, 4);

    let result = start(&host, start_body(PROJECT));
    assert_eq!(result["outcome"], "accepted");
    let id = result["data"]["session"]
        .as_str()
        .expect("an id")
        .to_owned();
    host.settle().await;

    assert_eq!(
        session_row(&host, &id),
        ("error".to_owned(), Some("startFailed".to_owned()))
    );
    assert_eq!(host.log_outcomes("start"), ["delivery-uncertain"]);
}

#[tokio::test(start_paused = true)]
async fn instruction_interrupt_and_stop_reach_the_agent_once_each() {
    let host = HostHarness::new([Script::new().pause("end").finish()], 1, 4);
    let id = host.start_by_command(0, "t").await;

    host.send_command(
        0,
        MessageType::Instruction,
        Some(&id),
        json!({ "text": "go on", "basis": 0 }),
    );
    host.settle().await;
    host.send_command(0, MessageType::Interrupt, Some(&id), json!({}));
    host.settle().await;
    host.send_command(0, MessageType::Stop, Some(&id), json!({}));
    host.settle().await;

    assert_eq!(
        host.launcher.agent(0).calls(),
        [
            ControlCall::Instruct("go on".to_owned()),
            ControlCall::Interrupt,
            ControlCall::Stop
        ]
    );
    for kind in ["instruction", "interrupt", "stop"] {
        assert_eq!(host.log_outcomes(kind), ["accepted"], "{kind}");
    }
    assert_eq!(
        session_row(&host, &id),
        ("done".to_owned(), Some("stopped".to_owned()))
    );
}

#[tokio::test(start_paused = true)]
async fn the_state_event_of_a_failed_call_is_published() {
    let host = HostHarness::new([Script::new().pause("end").finish()], 1, 4);
    let id = host.start_by_command(0, "t").await;
    host.launcher.agent(0).fail_next_call();

    host.send_command(
        0,
        MessageType::Instruction,
        Some(&id),
        json!({ "text": "x", "basis": 0 }),
    );
    host.settle().await;

    let latest = host.store.latest_seq(&id).expect("latest");
    let rows = host.store.outbox_due(i64::MAX, u32::MAX).expect("outbox");
    assert!(
        rows.iter()
            .any(|row| row.session_id == id && row.seq == latest),
        "the end is in the outbox, ready to publish"
    );
    assert_eq!(
        session_row(&host, &id),
        ("error".to_owned(), Some("agentControlFailed".to_owned()))
    );
    assert_eq!(host.log_outcomes("instruction"), ["delivery-uncertain"]);
}

#[tokio::test(start_paused = true)]
async fn a_session_command_needs_a_known_session() {
    let host = HostHarness::new([], 1, 4);
    let cases = [
        (MessageType::Instruction, json!({ "text": "x", "basis": 0 })),
        (MessageType::Interrupt, json!({})),
        (MessageType::Stop, json!({})),
        (
            MessageType::Answer,
            json!({ "requestId": "r1", "text": "x" }),
        ),
    ];
    for (kind, body) in cases {
        host.send_command(0, kind, Some(UNKNOWN_SESSION), body.clone());
        assert_eq!(host.last_result(0)["reason"], "unknownSession", "{kind:?}");
        host.send_command(0, kind, None, body);
        assert_eq!(host.last_result(0)["reason"], "malformed", "{kind:?}");
    }
}

/// Sends `start` and, before its agent was launched, a command of `kind` on the new session; the
/// id of the session and the result of the command.
pub(crate) fn start_then(host: &HostHarness, kind: MessageType, body: Value) -> (String, Value) {
    let started = start(host, start_body(PROJECT));
    let id = started["data"]["session"]
        .as_str()
        .expect("an id")
        .to_owned();
    host.send_command(0, kind, Some(&id), body);
    (id, host.last_result(0))
}

#[tokio::test(start_paused = true)]
async fn a_stop_right_after_start_ends_the_session_and_no_agent_runs() {
    let host = HostHarness::new([Script::new().pause("end").finish()], 1, 4);

    let (id, stopped) = start_then(&host, MessageType::Stop, json!({}));
    assert_eq!(stopped["outcome"], "accepted", "{stopped}");
    host.settle().await;

    assert!(host.launcher.specs().is_empty(), "no agent was launched");
    assert_eq!(
        session_row(&host, &id),
        ("done".to_owned(), Some("stopped".to_owned()))
    );
    assert_eq!(host.log_outcomes("start"), ["cancelled"]);
    assert_eq!(host.log_outcomes("stop"), ["accepted"]);
}

#[tokio::test(start_paused = true)]
async fn an_instruction_right_after_start_waits_for_the_agent_and_reaches_it() {
    let host = HostHarness::new([Script::new().pause("end").finish()], 1, 4);

    let (id, instructed) = start_then(
        &host,
        MessageType::Instruction,
        json!({ "text": "also this", "basis": 0 }),
    );
    assert_eq!(instructed["outcome"], "accepted", "{instructed}");
    host.settle().await;

    assert_eq!(
        host.launcher.agent(0).calls(),
        [ControlCall::Instruct("also this".to_owned())]
    );
    assert_eq!(host.log_outcomes("start"), ["accepted"]);
    assert_eq!(host.log_outcomes("instruction"), ["accepted"]);
    assert_eq!(session_row(&host, &id).0, "running");
}
