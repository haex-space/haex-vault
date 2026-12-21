//! A store that cannot be written (T047, FR-018; data-model.md, the durable rule of the command
//! log; contracts/protocol.md, "Results" and "Outputs"). The test store refuses writes through
//! `PRAGMA query_only`, which fails every transaction as a full disk would.

use std::io;
use std::sync::mpsc;
use std::time::Duration;

use haex_crdt::rusqlite::{ffi, Error as SqliteError};
use serde_json::{json, Value};

use crate::agent_host::host::commands::{Dropped, Received};
use crate::agent_host::host::request_store::RequestState;
use crate::agent_host::host::sessions::EndCleanup;
use crate::agent_host::host::store::{StoreError, StoredEvent};
use crate::agent_host::protocol::envelope::{Envelope, MessageType};
use crate::agent_host::protocol::limits::{
    FILE_LIFETIME_MS, MAX_HELD_RESULTS, OUTPUT_INLINE_BYTES,
};
use crate::agent_host::protocol::seal::{PeerKey, Seal};
use crate::agent_host::testing::controller_rig::open_output;
use crate::agent_host::testing::fake_agent::{big_text, ControlCall, Script};
use crate::agent_host::testing::harness::{HostHarness, PROJECT};
use crate::agent_host::testing::test_seal::TestSeal;

fn list(host: &HostHarness) -> Envelope {
    host.command(MessageType::List, None, json!({ "limit": 5 }))
}

fn results_of(host: &HostHarness, index: usize, nonce: &str) -> Vec<Value> {
    host.results_for(index)
        .into_iter()
        .map(|e| e.body)
        .filter(|body| body["of"] == nonce)
        .collect()
}

fn result_of(host: &HostHarness, index: usize, nonce: &str) -> Value {
    let mut results = results_of(host, index, nonce);
    assert_eq!(results.len(), 1, "exactly one result: {results:?}");
    results.remove(0)
}

fn sessions(host: &HostHarness) -> usize {
    host.store
        .transaction(|tx| tx.sessions_after(None, 100))
        .expect("the store")
        .len()
}

fn events(host: &HostHarness, id: &str) -> Vec<StoredEvent> {
    host.store
        .events_after(id, 0, u32::MAX)
        .expect("the events")
}

fn sqlite(code: i32) -> StoreError {
    StoreError::Sqlite(SqliteError::SqliteFailure(ffi::Error::new(code), None))
}

#[tokio::test(start_paused = true)]
async fn only_the_errors_of_a_store_that_cannot_be_written_count() {
    for code in [
        ffi::SQLITE_FULL,
        ffi::SQLITE_READONLY,
        ffi::SQLITE_BUSY,
        ffi::SQLITE_LOCKED,
        ffi::SQLITE_IOERR,
        ffi::SQLITE_CANTOPEN,
    ] {
        assert!(sqlite(code).is_unavailable(), "{code}");
    }
    for code in [
        ffi::SQLITE_CONSTRAINT,
        ffi::SQLITE_CORRUPT,
        ffi::SQLITE_MISMATCH,
    ] {
        assert!(!sqlite(code).is_unavailable(), "{code}");
    }
    assert!(StoreError::Io(io::Error::other("disk")).is_unavailable());
    for error in [
        StoreError::Corrupt("x"),
        StoreError::Closed,
        StoreError::Seal("x".to_owned()),
    ] {
        assert!(!error.is_unavailable(), "{error}");
    }
    let host = HostHarness::new([], 1, 4);
    host.store.refuse_writes(true);
    let error = host.store.time_high_water_ms().expect_err("refused");
    assert!(error.is_unavailable(), "{error}");
}

#[tokio::test(start_paused = true)]
async fn a_start_is_refused_store_unavailable_once_the_store_writes_again() {
    let host = HostHarness::new([Script::new().pause("p").finish()], 1, 4);
    let start = host.command(
        MessageType::Start,
        None,
        json!({ "project": PROJECT, "agent": "fake", "prompt": "p", "worktree": false }),
    );
    host.store.refuse_writes(true);
    assert_eq!(host.send_from(0, &start), Received::Held);
    assert_eq!(host.send_from(0, &start), Received::Held, "held once");
    assert!(host.tick().await.is_err(), "the probe fails");

    host.store.refuse_writes(false);
    assert!(
        results_of(&host, 0, &start.nonce).is_empty(),
        "no result before the probe"
    );
    assert!(host.log_outcomes("start").is_empty());
    assert_eq!(sessions(&host), 0);

    host.tick().await.expect("the probe commits");
    let result = result_of(&host, 0, &start.nonce);
    assert_eq!(result["outcome"], "refused", "{result}");
    assert_eq!(result["reason"], "storeUnavailable");
    assert_eq!(host.log_outcomes("start"), ["refused"]);
    assert_eq!(sessions(&host), 0, "a refused start has no effect");
    host.tick().await.expect("the next tick");
    assert_eq!(results_of(&host, 0, &start.nonce).len(), 1, "appended once");

    // The refusal recorded no nonce: the same command is evaluated anew and starts now.
    assert!(matches!(
        host.send_from(0, &start),
        Received::Answered { reason: None, .. }
    ));
    host.settle().await;
    assert_eq!(sessions(&host), 1);
}

#[tokio::test(start_paused = true)]
async fn launch_stop_log_outcomes_are_settled_after_the_store_recovers() {
    let host = HostHarness::new([Script::new().pause("end").finish()], 1, 4);
    let start = host.command(
        MessageType::Start,
        None,
        json!({ "project": PROJECT, "agent": "fake", "prompt": "fix the test", "worktree": true }),
    );
    host.send_from(0, &start);
    let started = host.last_result(0);
    let id = started["data"]["session"]
        .as_str()
        .expect("the id of the session")
        .to_owned();
    host.send_command(0, MessageType::Stop, Some(&id), json!({}));
    let stopped = host.last_result(0);
    assert_eq!(stopped["outcome"], "accepted", "{stopped}");

    host.store.refuse_writes(true);
    host.settle().await;
    assert_eq!(host.log_outcomes("start"), ["accepted-pending"]);
    assert_eq!(host.log_outcomes("stop"), ["accepted-pending"]);

    host.store.refuse_writes(false);
    host.tick().await.expect("the store writes again");
    assert_eq!(host.log_outcomes("start"), ["cancelled"]);
    assert_eq!(host.log_outcomes("stop"), ["accepted"]);
    let row = host
        .store
        .transaction(|tx| tx.session(&id))
        .expect("the store")
        .expect("the session");
    assert_eq!(
        (row.state, row.state_reason),
        ("error".to_owned(), Some("storeUnavailable".to_owned()))
    );
}

#[tokio::test(start_paused = true)]
async fn only_commands_of_accepted_senders_are_held_and_at_most_the_limit() {
    let host = HostHarness::new([], 1, 4);
    host.store.refuse_writes(true);
    let stranger = TestSeal::new(PeerKey([7; 32]));
    let sealed = stranger
        .seal(
            &host.host_key,
            &list(&host).to_bytes().expect("bytes"),
            host.clock.now(),
        )
        .expect("sealed");
    assert_eq!(
        host.intake.receive(&sealed).expect("no error"),
        Received::Dropped(Dropped::StoreUnavailable)
    );
    let mut nonces = Vec::new();
    for _ in 0..MAX_HELD_RESULTS {
        let envelope = list(&host);
        assert_eq!(host.send_from(0, &envelope), Received::Held);
        nonces.push(envelope.nonce);
    }
    let over = list(&host);
    assert_eq!(
        host.send_from(0, &over),
        Received::Dropped(Dropped::StoreUnavailable)
    );

    host.store.refuse_writes(false);
    host.tick().await.expect("the probe commits");
    let results: Vec<Value> = host.results_for(0).into_iter().map(|e| e.body).collect();
    let of: Vec<&str> = results
        .iter()
        .map(|r| r["of"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(of, nonces, "every held refusal, in order, and no other");
    assert!(results.iter().all(|r| r["reason"] == "storeUnavailable"));
    let log = host.store.command_log().expect("the log");
    assert_eq!(
        log.len(),
        MAX_HELD_RESULTS,
        "no row for the stranger or the one over"
    );
    assert!(log.iter().all(|row| row.sender == host.controllers[0].key));
}

#[tokio::test(start_paused = true)]
async fn a_held_refusal_is_lost_when_the_host_restarts_first() {
    let host = HostHarness::new([], 1, 4);
    host.store.refuse_writes(true);
    assert_eq!(host.send_from(0, &list(&host)), Received::Held);

    let host = host.restart([]);
    host.tick().await.expect("the new store writes");
    assert!(host.results_for(0).is_empty());
    assert!(host.log_outcomes("list").is_empty());
}

/// A host whose session printed `one`, then fails to write the step `two`: its task has ended.
async fn with_failed_step() -> (HostHarness, String, Vec<StoredEvent>) {
    let script = Script::new()
        .text("one")
        .pause("p")
        .text("two")
        .pause("q")
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, task) = host.start_session("t").await;
    host.settle().await;
    let before = events(&host, &id);
    assert_eq!(before.len(), 2);
    host.deliver().await;

    host.store.refuse_writes(true);
    host.launcher.agent(0).release("p");
    task.await.expect("the session task ends");
    assert_eq!(host.launcher.agent(0).calls(), [ControlCall::Stop]);
    (host, id, before)
}

#[tokio::test(start_paused = true)]
async fn a_session_whose_write_fails_stops_and_ends_store_unavailable_after_the_probe() {
    let (host, id, before) = with_failed_step().await;
    host.store.refuse_writes(false);
    assert_eq!(events(&host, &id), before, "the failed step has no number");
    assert_eq!(host.deliver().await.published, 0, "nothing was published");

    host.tick().await.expect("the probe commits");
    let after = events(&host, &id);
    assert_eq!(after[..2], before[..]);
    assert_eq!(after.len(), 3);
    assert_eq!(after[2].seq, 3);
    assert_eq!(
        after[2].body,
        json!({ "state": "error", "reason": "storeUnavailable" })
    );
    assert_eq!(host.deliver().await.published, 1);
    host.tick().await.expect("the next tick");
    assert_eq!(events(&host, &id).len(), 3, "ended once");
}

#[tokio::test(start_paused = true)]
async fn a_restart_before_the_store_writes_again_ends_the_session_host_restarted() {
    let (host, id, before) = with_failed_step().await;
    let host = host.restart([]);
    host.tick().await.expect("the new store writes");

    let after = events(&host, &id);
    assert_eq!(after[..2], before[..]);
    assert_eq!(after.len(), 3, "no number was used by the failed step");
    assert_eq!(after[2].seq, 3);
    assert_eq!(
        after[2].body,
        json!({ "state": "error", "reason": "hostRestarted" })
    );
}

#[tokio::test(start_paused = true)]
async fn a_queued_answer_is_cancelled_once_the_end_commits() {
    let script = Script::new()
        .ask("r1", "Which branch?")
        .pause("end")
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    host.send_command(
        0,
        MessageType::Instruction,
        Some(&id),
        json!({ "text": "a" }),
    );
    host.send_command(
        0,
        MessageType::Answer,
        Some(&id),
        json!({ "requestId": "r1", "text": "main" }),
    );
    host.settle().await;

    let jobs = host.sessions.queues().detach(&id);
    let rolled_back: Result<(), StoreError> = host.store.transaction(|tx| {
        host.sessions.end_in(
            tx,
            &id,
            "error",
            Some("storeUnavailable"),
            EndCleanup {
                closed_reason: "sessionEnded",
                jobs: &jobs,
                now: host.clock.now(),
            },
        )?;
        Err(StoreError::Corrupt("simulate a failed commit"))
    });
    assert!(matches!(rolled_back, Err(StoreError::Corrupt(_))));
    host.sessions.hold_error(&id);
    assert_eq!(
        host.log_outcomes("answer"),
        ["accepted-pending"],
        "the transaction rolled back its cancellation"
    );

    host.sessions
        .retry_held()
        .expect("the next transaction commits");
    assert_eq!(host.log_outcomes("answer"), ["cancelled"]);
    assert_eq!(
        host.store
            .transaction(|tx| tx.request_state(&id, "r1"))
            .expect("the store"),
        Some(RequestState::Closed)
    );
    let after = events(&host, &id);
    assert_eq!(
        after[after.len() - 2].body,
        json!({ "requestId": "r1", "reason": "sessionEnded" })
    );
    assert_eq!(
        after[after.len() - 1].body,
        json!({ "state": "error", "reason": "storeUnavailable" })
    );
    assert!(
        !agent
            .calls()
            .iter()
            .any(|call| matches!(call, ControlCall::Answer { .. })),
        "the answer never reached the agent"
    );
}

#[tokio::test(start_paused = true)]
async fn a_held_end_takes_the_queue_map_before_the_store() {
    let script = Script::new()
        .ask("r1", "Which branch?")
        .pause("end")
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, _task) = host.start_session("t").await;
    host.settle().await;
    let agent = host.launcher.agent(0);
    agent.hold_calls();
    host.send_command(
        0,
        MessageType::Instruction,
        Some(&id),
        json!({ "text": "a" }),
    );
    host.send_command(
        0,
        MessageType::Answer,
        Some(&id),
        json!({ "requestId": "r1", "text": "main" }),
    );
    host.settle().await;
    host.sessions.hold_error(&id);

    let (map_held, holding) = mpsc::channel();
    let (go, going) = mpsc::channel();
    let (wrote, writing) = mpsc::channel();
    let attach = {
        let sessions = host.sessions.clone();
        let store = host.store.clone();
        std::thread::spawn(move || {
            let written = sessions.queues().while_open(|| {
                map_held.send(()).expect("the test listens");
                going.recv().expect("the test listens");
                std::thread::sleep(Duration::from_millis(50));
                store.transaction(|tx| tx.skew_tolerance_ms())
            });
            wrote
                .send(written.map(|written| written.is_ok()))
                .expect("the test listens");
        })
    };
    holding.recv().expect("the queue map is held");

    let (started, retrying) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let sessions = host.sessions.clone();
    let retry = std::thread::spawn(move || {
        started.send(()).expect("the test listens");
        done.send(sessions.retry_held()).expect("the test listens");
    });
    retrying.recv().expect("the retry starts");
    go.send(()).expect("the attach thread listens");

    assert_eq!(
        writing
            .recv_timeout(Duration::from_secs(10))
            .expect("the store is written while the queue map is held"),
        Some(true)
    );
    let ended = finished
        .recv_timeout(Duration::from_secs(10))
        .expect("the held end does not wait for the store while it holds the queue map");
    assert_eq!(ended.expect("the end commits"), 1);
    retry.join().expect("the retry thread");
    attach.join().expect("the attach thread");
    assert_eq!(host.log_outcomes("answer"), ["cancelled"]);
}

/// A host with a stored output whose upload has ended while the store refused writes, and a
/// `list` refused in that time; the session, the fetch's nonce, the list's nonce and the hash.
async fn with_held_upload() -> (HostHarness, String, String, String) {
    let script = Script::new()
        .tool_result("read_file", big_text(4 * OUTPUT_INLINE_BYTES))
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let (id, task) = host.start_session("t").await;
    task.await.expect("the agent ends");
    let step = events(&host, &id).remove(1);
    let output = step.body["outputId"].as_str().expect("an output id");

    host.blob_server.hold_puts();
    let fetch = host.command(
        MessageType::Output,
        Some(&id),
        json!({ "outputId": output }),
    );
    assert_eq!(host.send_from(0, &fetch), Received::Deferred);
    host.settle().await;
    host.store.refuse_writes(true);
    let refused = list(&host);
    assert_eq!(host.send_from(0, &refused), Received::Held);
    host.blob_server.release_puts();
    host.settle().await;
    let sha = host.blob_server.puts().remove(0);
    (host, fetch.nonce, refused.nonce, sha)
}

#[tokio::test(start_paused = true)]
async fn an_upload_whose_end_cannot_be_written_is_answered_after_the_probe() {
    let (host, fetch, refused, _sha) = with_held_upload().await;
    host.store.refuse_writes(false);
    assert!(results_of(&host, 0, &fetch).is_empty());
    assert_eq!(host.log_outcomes("output"), ["accepted-pending"]);

    host.tick().await.expect("the probe commits");
    let of: Vec<Value> = host
        .results_for(0)
        .into_iter()
        .map(|e| e.body["of"].clone())
        .collect();
    assert_eq!(
        of,
        [json!(refused), json!(fetch)],
        "refusals before upload results"
    );
    let result = result_of(&host, 0, &fetch);
    assert_eq!(result["outcome"], "accepted", "{result}");
    let bytes = format!("read_file: {}", big_text(4 * OUTPUT_INLINE_BYTES)).into_bytes();
    assert_eq!(open_output(&host, &result["data"]), Some(bytes));
    assert_eq!(host.log_outcomes("output"), ["accepted"]);
}

#[tokio::test(start_paused = true)]
async fn a_held_upload_is_refused_in_a_restart_and_its_file_deleted_after_the_day() {
    let (host, fetch, _refused, sha) = with_held_upload().await;
    let host = host.restart([]);
    let result = result_of(&host, 0, &fetch);
    assert_eq!(result["reason"], "hostRestarted", "{result}");

    host.advance(FILE_LIFETIME_MS).await;
    assert_eq!(host.tick().await.expect("the tick"), 1);
    assert_eq!(host.blob_server.deletes(), [sha]);
    assert_eq!(host.blob_server.stored(), 0);
}
