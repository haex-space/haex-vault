//! The acceptance scenarios of user story 1: a controller's view of a session is the ordered,
//! complete list of its events, each once, also after an absence and with a misbehaving relay,
//! and the question of step 8 is answered through the relay.

use std::time::Duration;

use serde_json::json;

use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::protocol::limits::EVENT_VALIDITY_MS;
use crate::agent_host::testing::controller_rig::ControllerRig;
use crate::agent_host::testing::fake_agent::{big_text, ControlCall, Script};
use crate::agent_host::testing::harness::{HostHarness, START_MS};
use crate::agent_host::testing::memory_relay::Faults;

const DAY_MS: i64 = 24 * 60 * 60 * 1_000;

/// Lets the session task and the fake agent run until they wait.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(5)).await;
}

fn steps(script: Script, from: u32, to: u32) -> Script {
    (from..=to).fold(script, |script, n| script.text(&format!("step {n}")))
}

/// Twenty steps and the end; the agent holds at `a` after step 8 and at `b` after step 15.
/// The events: `created` is 1, step n is n + 1, the end is 22.
fn twenty_steps_with_pauses() -> Script {
    steps(
        steps(steps(Script::new(), 1, 8).pause("a"), 9, 15).pause("b"),
        16,
        20,
    )
    .finish()
}

fn twenty_steps() -> Script {
    steps(Script::new(), 1, 20).finish()
}

/// What the controller shows is exactly what the host stored.
fn assert_view_is_transcript(host: &HostHarness, rig: &ControllerRig, id: &str) {
    let stored = host.store.events_after(id, 0, u32::MAX).expect("events");
    let shown = rig.view.events(id);
    assert_eq!(shown.len(), stored.len(), "as many events");
    for (stored, shown) in stored.iter().zip(shown) {
        assert_eq!(shown.seq, stored.seq);
        assert_eq!(shown.kind, stored.kind);
        assert_eq!(shown.body, stored.body);
    }
}

#[tokio::test(start_paused = true)]
async fn twenty_steps_arrive_in_order_once() {
    let host = HostHarness::new([twenty_steps()], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");
    rig.exchange(&host).await;

    let numbers: Vec<u64> = rig.view.events(&id).iter().map(|e| e.seq).collect();
    assert_eq!(numbers, (1..=22).collect::<Vec<u64>>());
    assert!(rig.gaps().is_empty());
    assert_view_is_transcript(&host, &rig, &id);
    assert_eq!(rig.view.events(&id)[8].body["text"], "step 8");
}

#[tokio::test(start_paused = true)]
async fn a_controller_away_for_steps_9_to_15_sees_the_gap_and_gets_exactly_the_missing_events() {
    let host = HostHarness::new([twenty_steps_with_pauses()], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, task) = host.start_session("t").await;
    let agent = host.launcher.agent(0);
    settle().await;
    rig.exchange(&host).await;
    assert_eq!(rig.view.last_applied(&id), 9, "created and steps 1 to 8");

    // The controller goes away; steps 9 to 15 happen and are published to nobody.
    rig.disconnect();
    agent.release("a");
    settle().await;
    host.deliver().await;
    assert_eq!(host.store.latest_seq(&id).expect("latest"), 16);

    // It comes back without a replay from the relay, and compares with `list`.
    rig.connect(&host, host.clock.now() + 1)
        .await
        .expect("connected");
    let nonce = rig
        .send(&host, MessageType::List, None, json!({ "limit": 10 }))
        .await
        .expect("sent");
    rig.exchange(&host).await;
    let listed = rig.answer(&nonce).expect("a list result");
    assert_eq!(listed["data"]["sessions"][0]["latestSeq"], 16);
    assert_eq!(
        rig.view.last_applied(&id),
        16,
        "reconnect repairs the gap from history"
    );

    // `history` after its last applied event gives exactly the missing ones.
    let nonce = rig
        .send(
            &host,
            MessageType::History,
            Some(&id),
            json!({ "after": 9, "limit": 32 }),
        )
        .await
        .expect("sent");
    rig.exchange(&host).await;
    let answer = rig.answer(&nonce).expect("a history result");
    let got: Vec<u64> = answer["data"]["events"]
        .as_array()
        .expect("events")
        .iter()
        .map(|e| e["seq"].as_u64().expect("a number"))
        .collect();
    assert_eq!(got, (10..=16).collect::<Vec<u64>>());
    assert_eq!(rig.view.last_applied(&id), 16);

    // Then the live ones.
    agent.release("b");
    task.await.expect("ends");
    rig.exchange(&host).await;
    assert_eq!(rig.view.last_applied(&id), 22);
    assert_view_is_transcript(&host, &rig, &id);
}

#[tokio::test(start_paused = true)]
async fn duplicates_and_reordering_change_nothing() {
    let host = HostHarness::new([twenty_steps()], 1, 4);
    host.relay.set_faults(Faults {
        duplicate_per_mille: 1000,
        reorder_per_mille: 300,
        ..Faults::default()
    });
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");
    rig.exchange(&host).await;
    host.relay.set_faults(Faults::default());
    host.relay.release_held();
    rig.exchange(&host).await;
    rig.reconcile(&host).await;

    assert!(host.relay.delivered_len() > 22, "the relay did send copies");
    assert_view_is_transcript(&host, &rig, &id);
}

#[tokio::test(start_paused = true)]
async fn a_dropped_event_is_noticed_at_the_next_one_and_repaired_immediately() {
    let host = HostHarness::new([twenty_steps()], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");
    // The relay took event 12 and lost it.
    host.store
        .outbox_done(&id, 12, &rig.key())
        .expect("the row goes");
    rig.exchange(&host).await;

    assert!(rig.gaps().is_empty(), "the detected gap was repaired");
    assert_view_is_transcript(&host, &rig, &id);
    assert_eq!(rig.view.last_applied(&id), 22);
}

#[tokio::test(start_paused = true)]
async fn a_dropped_final_event_is_found_by_the_list_comparison() {
    let host = HostHarness::new([twenty_steps()], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");
    // The last event, the end of the session, is lost and no later event follows.
    host.store
        .outbox_done(&id, 22, &rig.key())
        .expect("the row goes");
    rig.exchange(&host).await;
    assert_eq!(rig.view.last_applied(&id), 21);
    assert!(rig.gaps().is_empty(), "no later number shows anything");

    let sent = rig.reconcile(&host).await;
    assert!(sent > 0);
    assert_eq!(rig.view.last_applied(&id), 22);
    assert_view_is_transcript(&host, &rig, &id);
}

#[tokio::test(start_paused = true)]
async fn a_control_result_gap_is_repaired_immediately_with_original_numbers() {
    let host = HostHarness::new([], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.subscribe(&host, 0).await.expect("connected");

    let first = rig
        .send(&host, MessageType::List, None, json!({ "limit": 5 }))
        .await
        .expect("sent");
    host.pump_host().await;
    // The relay took result 1 and lost it.
    host.store
        .outbox_done("", 1, &rig.key())
        .expect("the row goes");
    rig.send(&host, MessageType::List, None, json!({ "limit": 5 }))
        .await
        .expect("sent");
    rig.exchange(&host).await;
    assert!(rig.gaps().is_empty(), "the control-stream gap was repaired");
    assert!(
        rig.answer(&first).is_some(),
        "the recovered result is indexed"
    );
    let results = rig.view.results();
    assert_eq!(results[0].seq, 1);
    assert_eq!(results[0].kind, "list", "from the retained results");
    assert_eq!(results[0].body["of"], first.as_str());
    let numbers: Vec<u64> = results.iter().map(|r| r.seq).collect();
    assert_eq!(
        numbers,
        (1..=u64::try_from(numbers.len()).expect("a count")).collect::<Vec<_>>()
    );
    assert!(numbers.len() >= 3);
}

#[tokio::test(start_paused = true)]
async fn a_controller_away_longer_than_the_relay_keeps_things_still_gets_everything() {
    let host = HostHarness::new([twenty_steps()], 1, 4);
    host.relay.set_faults(Faults {
        retention_ms: Some(1_000),
        ..Faults::default()
    });
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");
    host.deliver().await;
    host.advance(10_000).await;

    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    assert_view_is_transcript(&host, &rig, &id);
    assert_eq!(rig.view.last_applied(&id), 22);
}

#[tokio::test(start_paused = true)]
async fn after_thirty_days_history_still_returns_the_events_inside_a_fresh_result() {
    let host = HostHarness::new([twenty_steps()], 1, 4);
    let (id, task) = host.start_session("t").await;
    task.await.expect("ends");
    host.advance(EVENT_VALIDITY_MS + DAY_MS).await;

    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, host.clock.now())
        .await
        .expect("connected");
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
    let events = answer["data"]["events"].as_array().expect("events");
    assert_eq!(events.len(), 22);
    assert_eq!(events[0]["createdAt"], START_MS, "the original time stays");
    let (issued, expires) = rig.result_times(&nonce).expect("times");
    assert_eq!(issued, host.clock.now(), "the envelope is new");
    assert_eq!(expires, issued + EVENT_VALIDITY_MS);
    assert_eq!(rig.view.last_applied(&id), 22);
}

#[tokio::test(start_paused = true)]
async fn the_question_of_step_8_is_answered_through_the_relay() {
    let script = steps(steps(Script::new(), 1, 8).ask("r1", "Which branch?"), 9, 20).finish();
    let host = HostHarness::new([script], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, task) = host.start_session("t").await;
    settle().await;
    rig.exchange(&host).await;
    assert!(rig.view.answerable(&id, "r1"), "the question arrived whole");

    let nonce = rig
        .send(
            &host,
            MessageType::Answer,
            Some(&id),
            json!({ "requestId": "r1", "text": "main" }),
        )
        .await
        .expect("sent");
    rig.exchange(&host).await;
    assert_eq!(rig.answer(&nonce).expect("a result")["outcome"], "accepted");
    task.await.expect("ends");
    rig.exchange(&host).await;

    let kinds: Vec<&str> = rig
        .view
        .events(&id)
        .iter()
        .map(|e| e.kind.as_str())
        .collect();
    assert_eq!(&kinds[9..13], ["request", "state", "answered", "state"]);
    assert_eq!(kinds.last(), Some(&"state"));
    assert!(rig.gaps().is_empty());
    assert!(!rig.view.answerable(&id, "r1"));
    assert_view_is_transcript(&host, &rig, &id);
    assert_eq!(
        host.launcher.agent(0).calls(),
        [ControlCall::Answer {
            request: "r1".to_owned(),
            text: "main".to_owned()
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn a_shortened_request_is_answerable_once_the_controller_fetched_all_of_it() {
    let prompt = big_text(6 * 1024);
    let script = Script::new()
        .ask_with(
            "r1",
            "approval",
            &prompt,
            &["yes".to_owned(), "no".to_owned()],
        )
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, _task) = host.start_session("t").await;
    settle().await;
    rig.exchange(&host).await;

    assert!(!rig.view.answerable(&id, "r1"), "only a preview arrived");
    assert!(rig.fetch_request(&host, &id, "r1").await);
    assert!(rig.view.answerable(&id, "r1"));
    let whole = rig
        .view
        .whole_request(&id, "r1")
        .expect("the whole request");
    assert_eq!(whole["prompt"], prompt);
    assert_eq!(whole["options"], json!(["yes", "no"]));
}
