use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::{backoff_ms, Pass};
use crate::agent_host::host::agent::Line;
use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::protocol::limits::EVENT_VALIDITY_MS;
use crate::agent_host::testing::controller_rig::ControllerRig;
use crate::agent_host::testing::fake_agent::Script;
use crate::agent_host::testing::harness::{HostHarness, START_MS};

const SECOND_MS: i64 = 1_000;

fn due(host: &HostHarness) -> usize {
    host.store
        .outbox_due(i64::MAX, u32::MAX)
        .expect("the outbox")
        .len()
}

/// A finished session of three events (created, one step, the end) on a host with `controllers`.
async fn finished_session(controllers: u8) -> (HostHarness, String) {
    let host = HostHarness::new([Script::new().text("hi").finish()], controllers, 4);
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");
    (host, id)
}

#[test]
fn the_pause_doubles_up_to_a_limit() {
    assert_eq!(backoff_ms(0), 1_000);
    assert_eq!(backoff_ms(1), 2_000);
    assert_eq!(backoff_ms(2), 4_000);
    assert_eq!(backoff_ms(9), 300_000, "the limit");
    assert_eq!(backoff_ms(40), 300_000, "and it stays");
}

#[tokio::test(start_paused = true)]
async fn an_event_is_stored_first_then_published_once_per_accepted_controller() {
    let host = HostHarness::new([Script::new().text("hi").finish()], 2, 4);
    let mut rigs = [ControllerRig::new(&host, 0), ControllerRig::new(&host, 1)];
    for rig in &mut rigs {
        rig.subscribe(&host, 0).await.expect("connected");
    }
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");

    // Stored, with a copy sealed for each controller, and nothing is on the relay yet.
    assert_eq!(host.store.latest_seq(&id).expect("latest"), 3);
    assert_eq!(due(&host), 3 * 2);
    assert_eq!(host.relay.stored_len(), 0);

    let pass = host.outbox.pass().await.expect("a pass");
    assert_eq!(
        pass,
        Pass {
            published: 6,
            retried: 0,
            expired: 0
        }
    );
    assert_eq!(due(&host), 0, "a row is removed after the relay took it");
    for rig in &mut rigs {
        assert_eq!(rig.pump(), 3, "each controller got each event once");
        assert_eq!(rig.view.last_applied(&id), 3);
    }
    // The events stay in the transcript: only the outbox row went.
    assert_eq!(host.store.latest_seq(&id).expect("latest"), 3);
}

#[tokio::test(start_paused = true)]
async fn a_result_goes_to_its_recipient_only() {
    let host = HostHarness::new([], 2, 4);
    let mut rigs = [ControllerRig::new(&host, 0), ControllerRig::new(&host, 1)];
    for rig in &mut rigs {
        rig.connect(&host, 0).await.expect("connected");
    }
    host.send_command(0, MessageType::List, None, json!({ "limit": 5 }));
    host.outbox.pass().await.expect("a pass");

    assert_eq!(rigs[0].pump(), 1);
    assert_eq!(rigs[1].pump(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_relay_error_keeps_the_row_and_retries_with_back_off() {
    let (host, id) = finished_session(1).await;
    host.relay
        .add_offline_window(START_MS, START_MS + 10 * SECOND_MS);
    let mut rig = ControllerRig::new(&host, 0);

    let pass = host.outbox.pass().await.expect("a pass");
    assert_eq!(
        (pass.published, pass.retried),
        (0, 3),
        "the whole batch waits"
    );
    assert_eq!(due(&host), 3, "the rows stay");
    let rows = host.store.outbox_due(i64::MAX, 10).expect("rows");
    assert!(rows.iter().all(|row| row.attempts == 1));
    assert!(rows
        .iter()
        .all(|row| row.next_try_at == START_MS + SECOND_MS));

    // Before the pause is over nothing is due, so nothing is tried.
    let pass = host.outbox.pass().await.expect("a pass");
    assert_eq!(pass, Pass::default());

    // After the first pause the relay is still down: the pause doubles.
    host.advance(SECOND_MS).await;
    let pass = host.outbox.pass().await.expect("a pass");
    assert_eq!(pass.retried, 3);
    let rows = host.store.outbox_due(i64::MAX, 10).expect("rows");
    assert!(rows.iter().all(|row| row.attempts == 2));
    assert!(rows
        .iter()
        .all(|row| row.next_try_at == START_MS + SECOND_MS + 2 * SECOND_MS));

    // When the relay is back, the next due pass publishes everything.
    host.advance(10 * SECOND_MS).await;
    let pass = host.outbox.pass().await.expect("a pass");
    assert_eq!(pass.published, 3);
    assert_eq!(due(&host), 0);
    rig.connect(&host, 0).await.expect("connected");
    rig.pump();
    assert_eq!(rig.view.last_applied(&id), 3);
}

#[tokio::test(start_paused = true)]
async fn an_expired_envelope_is_not_published_and_the_controller_gets_it_through_history() {
    let host = HostHarness::new([Script::new().text("hi").finish()], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.subscribe(&host, 0).await.expect("connected");
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");
    host.advance(EVENT_VALIDITY_MS + 1).await;

    let pass = host.outbox.pass().await.expect("a pass");
    assert_eq!(
        pass,
        Pass {
            published: 0,
            retried: 0,
            expired: 3
        }
    );
    assert_eq!(due(&host), 0, "dropped, not kept");
    assert_eq!(rig.pump(), 0, "nothing expired was sent as current");

    // The events are still in the transcript, and `history` brings them in a fresh envelope.
    let nonce = rig
        .send(
            &host,
            MessageType::History,
            Some(&id),
            json!({ "after": 0, "limit": 32 }),
        )
        .await
        .expect("sent");
    rig.exchange(&host).await;
    let answer = rig.answer(&nonce).expect("an answer");
    assert_eq!(answer["outcome"], "accepted");
    assert_eq!(rig.view.last_applied(&id), 3);
}

#[tokio::test(start_paused = true)]
async fn a_session_runs_to_its_end_with_the_relay_offline_and_the_outbox_flushes_later() {
    let script = Script::new().text("one").text("two").finish();
    let host = HostHarness::new([script], 1, 4);
    host.relay
        .add_offline_window(START_MS, START_MS + 60 * SECOND_MS);
    let (id, task) = host.start_session("t").await;
    task.await
        .expect("the session ends although no event could be published");

    // The transcript is complete.
    let events = host.store.events_after(&id, 0, 100).expect("events");
    assert_eq!(events.len(), 4);
    assert_eq!(events.last().expect("last").body["state"], "done");
    let pass = host.outbox.pass().await.expect("a pass");
    assert_eq!(pass.published, 0);
    assert_eq!(due(&host), 4, "all of it waits in the outbox");

    // The relay returns: the outbox flushes, in order, and the controller has everything.
    host.advance(120 * SECOND_MS).await;
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    host.deliver().await;
    rig.pump();
    let seen: Vec<u64> = rig.view.events(&id).iter().map(|e| e.seq).collect();
    assert_eq!(seen, [1, 2, 3, 4]);
    assert_eq!(due(&host), 0);
}

#[tokio::test(start_paused = true)]
async fn the_background_task_publishes_when_a_session_writes_and_after_a_back_off() {
    let host = HostHarness::new([Script::new().text("hi").finish()], 1, 4);
    host.relay
        .add_offline_window(START_MS, START_MS + 3 * SECOND_MS);
    let mut rig = ControllerRig::new(&host, 0);
    let runner = Arc::clone(&host.outbox).spawn();

    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(rig.pump(), 0, "the relay is down: the rows wait");

    // The clock of the host and the time of the task move together.
    host.advance(4 * SECOND_MS).await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    rig.connect(&host, 0).await.expect("connected");
    rig.pump();
    assert_eq!(rig.view.last_applied(&id), 3);
    assert_eq!(due(&host), 0);
    runner.abort();
}

#[tokio::test(start_paused = true)]
async fn a_pass_takes_the_streams_in_turns_so_a_backlog_holds_up_no_other_stream() {
    let host = HostHarness::new([], 1, 4);
    let a = host.create_session("a");
    for n in 0..100 {
        let step = Line::Text {
            text: format!("step {n}"),
        };
        host.sessions.record_step(&a, &step).expect("a step");
    }
    host.advance(SECOND_MS).await;
    let b = host.create_session("b");
    host.send_command(0, MessageType::List, None, json!({ "limit": 5 }));

    // The first of every stream, then the second, ...: the new event of `b` and the result on
    // the control stream (session "") do not wait behind the 101 events of `a`.
    let due = host.store.outbox_due(host.clock.now(), 4).expect("due");
    let order: Vec<(&str, u64)> = due.iter().map(|r| (r.session_id.as_str(), r.seq)).collect();
    assert_eq!(
        order,
        [(a.as_str(), 1), ("", 1), (b.as_str(), 1), (a.as_str(), 2)]
    );
}
