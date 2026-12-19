//! The randomised runs of the success criteria (T061): SC-001 (a misbehaving relay changes nothing
//! a controller ends up showing), SC-002 (a controller away for 10,000 events catches up, each
//! once) and SC-005 (restarts at random points reuse no number, lose no event and accept no used
//! nonce again). Every run uses the production SQLite store in a temporary file. The seed comes
//! from `AGENT_HOST_SEED`; a failing run prints it.

use std::collections::{BTreeMap, HashSet};

use serde_json::json;

use crate::agent_host::host::commands::{Dropped, Received};
use crate::agent_host::protocol::envelope::{Envelope, MessageType, Outcome, Reason};
use crate::agent_host::testing::controller_rig::ControllerRig;
use crate::agent_host::testing::fake_agent::Script;
use crate::agent_host::testing::harness::HostHarness;
use crate::agent_host::testing::memory_relay::Faults;
use crate::agent_host::testing::rng::Rng;

const SC001_RUNS: u64 = 1_000;
const SC002_EVENTS: u32 = 10_000;
const SC005_RESTARTS: u32 = 100;
const MINUTE_MS: i64 = 60_000;

fn offline_window(now_ms: i64, offset_ms: u64, duration_ms: u64) -> (i64, i64) {
    let from = now_ms + 1 + i64::try_from(offset_ms).expect("small");
    let to = from + 1 + i64::try_from(duration_ms).expect("small");
    (from, to)
}

fn steps(from: u32, to: u32) -> Script {
    (from..=to).fold(Script::new(), |script, n| script.text(&format!("step {n}")))
}

/// What the controller shows of `id` is exactly what the host stored: every number once, in order.
fn assert_view_is_transcript(host: &HostHarness, rig: &ControllerRig, id: &str, run: u64) {
    let stored = host.store.events_after(id, 0, u32::MAX).expect("events");
    let shown = rig.view.events(id);
    assert_eq!(shown.len(), stored.len(), "run {run}: as many events");
    for (stored, shown) in stored.iter().zip(shown) {
        assert_eq!(
            (shown.seq, &shown.kind, &shown.body),
            (stored.seq, &stored.kind, &stored.body),
            "run {run}"
        );
    }
}

/// Faults of every kind, each at a random strength.
fn random_faults(rng: &mut Rng) -> Faults {
    let delay = rng.below(3_000);
    Faults {
        delay_ms: (0, delay),
        drop_per_mille: u32::try_from(rng.below(200)).expect("small"),
        duplicate_per_mille: u32::try_from(rng.below(300)).expect("small"),
        reorder_per_mille: u32::try_from(rng.below(300)).expect("small"),
        retention_ms: None,
    }
}

#[tokio::test(start_paused = true)]
async fn sc001_a_misbehaving_relay_changes_nothing_the_controller_shows() {
    let mut rng = Rng::from_env_or(0x5C_0001);
    let _guard = rng.guard();
    for run in 0..SC001_RUNS {
        let count = 1 + u32::try_from(rng.below(25)).expect("small");
        let host = HostHarness::seeded([steps(1, count).finish()], 1, 4, rng.next_u64());
        host.relay.set_faults(random_faults(&mut rng));
        if rng.chance_per_mille(500) {
            let (from, to) =
                offline_window(host.clock.now(), rng.below(20_000), rng.below(120_000));
            host.relay.add_offline_window(from, to);
        }
        let mut rig = ControllerRig::new(&host, 0);
        rig.connect(&host, 0)
            .await
            .expect("the relay is up at the start");
        let (id, task) = host.start_session("t").await;
        task.await.expect("the session ends");
        for _ in 0..1 + rng.below(8) {
            rig.exchange(&host).await;
            host.advance(1 + i64::try_from(rng.below(20_000)).expect("small"))
                .await;
        }

        // The relay behaves again; what was held, delayed or retried arrives, and one comparison
        // repairs what was lost.
        host.relay.set_faults(Faults::default());
        host.relay.release_held();
        host.advance(10 * MINUTE_MS).await;
        rig.exchange(&host).await;
        rig.reconcile(&host).await;

        assert_view_is_transcript(&host, &rig, &id, run);
        assert_eq!(
            rig.view.last_applied(&id),
            u64::from(count) + 2,
            "run {run}: created, the steps and the end"
        );
        assert!(rig.gaps().is_empty(), "run {run}");
    }
}

#[cfg(test)]
#[path = "randomised_tests_tests.rs"]
mod tests;

#[tokio::test(start_paused = true)]
async fn sc002_a_controller_away_for_10000_events_catches_up_each_once() {
    let script = (10..10 + SC002_EVENTS)
        .fold(steps(1, 9).pause("away"), |script, n| {
            script.text(&format!("step {n}"))
        })
        .finish();
    let host = HostHarness::new([script], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (id, task) = host.start_session("t").await;
    host.settle().await;
    rig.exchange(&host).await;
    assert_eq!(rig.view.last_applied(&id), 10, "created and steps 1 to 9");

    rig.disconnect();
    host.launcher.agent(0).release("away");
    task.await.expect("the session ends");
    host.deliver().await;
    let latest = host.store.latest_seq(&id).expect("latest");
    assert_eq!(latest, u64::from(SC002_EVENTS) + 11);

    // Back without a replay from the relay: the comparison with `list` and `history` repair it.
    host.advance(1).await;
    rig.connect(&host, host.clock.now()).await.expect("back");

    let numbers: Vec<u64> = rig.view.events(&id).iter().map(|e| e.seq).collect();
    assert_eq!(
        numbers,
        (1..=latest).collect::<Vec<u64>>(),
        "each once, in order"
    );
    assert_view_is_transcript(&host, &rig, &id, 0);
}

#[tokio::test(start_paused = true)]
async fn sc005_restarts_at_random_points_reuse_no_number_lose_no_event_and_accept_no_used_nonce() {
    let mut rng = Rng::from_env_or(0x5C_0005);
    let _guard = rng.guard();
    let mut host = HostHarness::seeded([], 1, 1_000, rng.next_u64());
    let mut sessions: Vec<String> = Vec::new();
    let mut accepted: Vec<Envelope> = Vec::new();
    let mut replayed: HashSet<String> = HashSet::new();
    let mut last_result_seq = 0;

    for round in 0..SC005_RESTARTS {
        // Some sessions start and run part of the way; some commands are accepted.
        for _ in 0..rng.below(3) {
            let count = 1 + u32::try_from(rng.below(6)).expect("small");
            let script = if rng.chance_per_mille(500) {
                steps(1, count).pause("p").text("after").finish()
            } else {
                steps(1, count).finish()
            };
            host.launcher.push(script);
            let (id, _task) = host.start_session("t").await;
            sessions.push(id);
        }
        for _ in 0..rng.below(4) {
            let list = host.command(MessageType::List, None, json!({ "limit": 5 }));
            match host.send_from(0, &list) {
                Received::Answered {
                    result_seq,
                    reason: None,
                    ..
                } => {
                    assert!(result_seq > last_result_seq, "round {round}: a new number");
                    last_result_seq = result_seq;
                    accepted.push(list);
                }
                other => panic!("round {round}: {other:?}"),
            }
        }
        // The restart comes at a random point: before or after the agents ran.
        if rng.chance_per_mille(500) {
            host.settle().await;
        }
        let before: BTreeMap<String, Vec<_>> = sessions
            .iter()
            .map(|id| {
                (
                    id.clone(),
                    host.store.events_after(id, 0, u32::MAX).expect("events"),
                )
            })
            .collect();

        host = host.restart([]);

        for (id, earlier) in &before {
            let after = host.store.events_after(id, 0, u32::MAX).expect("events");
            assert_eq!(
                after[..earlier.len()],
                earlier[..],
                "round {round}: nothing lost or changed"
            );
            let numbers: Vec<u64> = after.iter().map(|e| e.seq).collect();
            let expected: Vec<u64> = (1..=u64::try_from(numbers.len()).expect("a count")).collect();
            assert_eq!(
                numbers, expected,
                "round {round}: no number reused or skipped"
            );
        }
        // Every used nonce that is still valid is refused: its first copy is answered `replay`,
        // a later one dropped.
        let now = host.clock.now();
        accepted.retain(|envelope| envelope.expires_at > now);
        for envelope in &accepted {
            let received = host.send_from(0, envelope);
            if replayed.insert(envelope.nonce.clone()) {
                assert_eq!(
                    received,
                    Received::Answered {
                        result_seq: last_result_seq + 1,
                        outcome: Outcome::Refused,
                        reason: Some(Reason::Replay),
                    },
                    "round {round}"
                );
                last_result_seq += 1;
            } else {
                assert_eq!(
                    received,
                    Received::Dropped(Dropped::Replay),
                    "round {round}"
                );
            }
        }
        host.advance(i64::try_from(rng.below(20_000)).expect("small"))
            .await;
    }

    // Every session is closed, each with its own unique numbers.
    let ids: HashSet<&String> = sessions.iter().collect();
    assert_eq!(ids.len(), sessions.len(), "no session id reused");
}
