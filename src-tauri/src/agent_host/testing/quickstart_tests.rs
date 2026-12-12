//! The scenario of quickstart.md, "What to look at by hand", as one runnable test (T066). Each
//! step names the line of the quickstart it checks.

use serde_json::json;

use super::controller_rig::ControllerRig;
use super::fake_agent::Script;
use super::harness::{HostHarness, PROJECT};
use super::memory_relay::Faults;
use crate::agent_host::host::commands::Received;
use crate::agent_host::protocol::envelope::{Envelope, MessageType, Outcome, Reason};
use crate::agent_host::protocol::limits::DEFAULT_START_VALIDITY_MS;

const MINUTE_MS: i64 = 60_000;

fn steps(script: Script, from: u32, to: u32) -> Script {
    (from..=to).fold(script, |script, n| script.text(&format!("step {n}")))
}

/// Steps 1 to 8, a question, steps 9 to 15 after `a`, steps 16 to 20 after `b`, the end.
/// The events: `created` 1, steps 1 to 8 are 2 to 9, the question 10 to 13 (`request`, `state`,
/// `answered`, `state`), step n after it n + 5.
fn twenty_steps_with_a_question() -> Script {
    let script = steps(Script::new(), 1, 8)
        .ask("r1", "Which branch?")
        .pause("a");
    steps(steps(script, 9, 15).pause("b"), 16, 20).finish()
}

fn assert_view_is_transcript(host: &HostHarness, rig: &ControllerRig, id: &str) {
    let stored = host.store.events_after(id, 0, u32::MAX).expect("events");
    let shown: Vec<_> = rig
        .view
        .events(id)
        .iter()
        .map(|e| (e.seq, e.kind.clone(), e.body.clone()))
        .collect();
    let stored: Vec<_> = stored
        .into_iter()
        .map(|e| (e.seq, e.kind, e.body))
        .collect();
    assert_eq!(shown, stored);
}

/// 1 to 3: in order, the question answered once, and an absence repaired by `list` and `history`.
#[tokio::test(start_paused = true)]
async fn quickstart_steps_1_to_3() {
    let host = HostHarness::new([twenty_steps_with_a_question()], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, task) = host.start_session("quickstart").await;
    host.settle().await;
    rig.exchange(&host).await;

    // 1. Everything up to the question arrived, in order.
    let numbers: Vec<u64> = rig.view.events(&id).iter().map(|e| e.seq).collect();
    assert_eq!(numbers, (1..=11).collect::<Vec<u64>>());
    assert!(rig.view.answerable(&id, "r1"));

    // 2. The answer is accepted; a second one is refused `alreadyAnswered`.
    let answer = json!({ "requestId": "r1", "text": "main" });
    let first = rig
        .send(&host, MessageType::Answer, Some(&id), answer.clone())
        .await
        .expect("sent");
    rig.exchange(&host).await;
    let second = rig
        .send(&host, MessageType::Answer, Some(&id), answer)
        .await
        .expect("sent");
    rig.exchange(&host).await;
    assert_eq!(rig.answer(&first).expect("a result")["outcome"], "accepted");
    assert_eq!(
        rig.answer(&second).expect("a result")["reason"],
        "alreadyAnswered"
    );

    // 3. Away for steps 9 to 15 while the relay drops and duplicates.
    rig.disconnect();
    host.relay.set_faults(Faults {
        drop_per_mille: 300,
        duplicate_per_mille: 300,
        ..Faults::default()
    });
    host.launcher.agent(0).release("a");
    host.settle().await;
    host.deliver().await;
    host.relay.set_faults(Faults::default());
    let held = rig.view.last_applied(&id);
    assert_eq!(held, 13, "up to the second answer's state");

    rig.subscribe(&host, host.clock.now() + 1)
        .await
        .expect("back");
    let listed = rig
        .send(&host, MessageType::List, None, json!({ "limit": 10 }))
        .await
        .expect("sent");
    rig.exchange(&host).await;
    let latest = host.store.latest_seq(&id).expect("latest");
    assert_eq!(latest, 20, "steps 9 to 15 are 14 to 20");
    assert_eq!(
        rig.answer(&listed).expect("a list result")["data"]["sessions"][0]["latestSeq"],
        latest
    );
    let history = rig
        .send(
            &host,
            MessageType::History,
            Some(&id),
            json!({ "after": held, "limit": 32 }),
        )
        .await
        .expect("sent");
    rig.exchange(&host).await;
    let got: Vec<u64> = rig.answer(&history).expect("a history result")["data"]["events"]
        .as_array()
        .expect("events")
        .iter()
        .map(|e| e["seq"].as_u64().expect("a number"))
        .collect();
    assert_eq!(got, (held + 1..=latest).collect::<Vec<u64>>());

    host.launcher.agent(0).release("b");
    task.await.expect("the session ends");
    rig.exchange(&host).await;
    assert_view_is_transcript(&host, &rig, &id);
}

/// 4: a `start` 13 minutes old is refused `expired`; the same wish anew starts.
#[tokio::test(start_paused = true)]
async fn quickstart_step_4() {
    let host = HostHarness::new([Script::new().finish()], 1, 4);
    let body = json!({ "project": PROJECT, "agent": "fake", "prompt": "p", "worktree": false });
    let issued = host.clock.now();
    let start = Envelope::new(
        None,
        1,
        MessageType::Start,
        issued,
        issued + DEFAULT_START_VALIDITY_MS,
        body.clone(),
    );
    host.advance(13 * MINUTE_MS).await;
    assert!(matches!(
        host.send_from(0, &start),
        Received::Answered {
            reason: Some(Reason::Expired),
            ..
        }
    ));
    assert!(matches!(
        host.send_command(0, MessageType::Start, None, body),
        Received::Answered {
            outcome: Outcome::Accepted,
            ..
        }
    ));
}

/// 5: a restart in the middle of a session keeps the transcript, ends it `hostRestarted`, and
/// the next event has the next number.
#[tokio::test(start_paused = true)]
async fn quickstart_step_5() {
    let host = HostHarness::new([steps(Script::new(), 1, 3).pause("p").finish()], 1, 4);
    let (id, _task) = host.start_session("quickstart").await;
    host.settle().await;
    let before = host.store.events_after(&id, 0, u32::MAX).expect("events");

    let host = host.restart([]);
    let after = host.store.events_after(&id, 0, u32::MAX).expect("events");
    assert_eq!(after[..before.len()], before[..]);
    assert_eq!(after.len(), before.len() + 1);
    let last = after.last().expect("the end");
    assert_eq!(last.seq, before.last().expect("events").seq + 1);
    assert_eq!(
        last.body,
        json!({ "state": "error", "reason": "hostRestarted" })
    );
}

/// 7: a session runs while the relay is offline from the start; the controller catches up when it
/// returns.
#[tokio::test(start_paused = true)]
async fn quickstart_step_7() {
    let host = HostHarness::new([steps(Script::new(), 1, 20).finish()], 1, 4);
    // The host reads its inbox before the relay goes away.
    host.deliver().await;
    let now = host.clock.now();
    host.relay.add_offline_window(now, now + 5 * MINUTE_MS);
    let (id, task) = host.start_session("quickstart").await;
    task.await.expect("the session ends");
    host.deliver().await;
    assert_eq!(
        host.store.latest_seq(&id).expect("latest"),
        22,
        "the transcript is whole"
    );
    assert_eq!(host.relay.stored_len(), 0, "nothing reached the relay");

    host.advance(10 * MINUTE_MS).await;
    host.deliver().await;
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("the relay is back");
    rig.exchange(&host).await;
    assert_view_is_transcript(&host, &rig, &id);
}
