//! User story 3 (tasks T041): several sessions of one host stay apart. Each has its own numbers,
//! requests and view at the controller; one does not hold up another; a copy links to its
//! original; the limit of parallel sessions holds.

use serde_json::{json, Value};

use crate::agent_host::controller::view::Item;
use crate::agent_host::protocol::envelope::MessageType;
use crate::agent_host::protocol::limits::MAX_PAGE_ITEMS;
use crate::agent_host::testing::controller_rig::ControllerRig;
use crate::agent_host::testing::fake_agent::Script;
use crate::agent_host::testing::harness::HostHarness;
use crate::agent_host::testing::memory_relay::Faults;

/// The events of session `id` as the host stored them, in the form of the view.
fn stored(host: &HostHarness, id: &str) -> Vec<Item> {
    host.store
        .events_after(id, 0, u32::MAX)
        .expect("the events")
        .into_iter()
        .map(|event| Item {
            seq: event.seq,
            kind: event.kind,
            body: event.body,
        })
        .collect()
}

fn state(host: &HostHarness, id: &str) -> String {
    host.store
        .transaction(|tx| tx.session(id))
        .expect("the store")
        .expect("the session")
        .state
}

/// The entry of session `id` in the host's `list`, asked by controller 0.
fn listed(host: &HostHarness, id: &str) -> Value {
    host.send_command(
        0,
        MessageType::List,
        None,
        json!({ "limit": MAX_PAGE_ITEMS }),
    );
    let result = host.last_result(0);
    result["data"]["sessions"]
        .as_array()
        .expect("sessions")
        .iter()
        .find(|session| session["id"] == id)
        .cloned()
        .expect("the session is listed")
}

/// A script of `steps` text steps, a question `request`, and the end.
fn chatty(name: &str, steps: usize, request: &str) -> Script {
    (0..steps)
        .fold(Script::new(), |script, n| {
            script.text(&format!("{name} {n}"))
        })
        .ask(request, &format!("{name}?"))
        .finish()
}

#[tokio::test(start_paused = true)]
async fn three_sessions_interleave_on_the_relay_and_the_controller_rebuilds_each() {
    let host = HostHarness::new(
        [
            chatty("a", 5, "r1"),
            chatty("b", 7, "r1"),
            chatty("c", 3, "r1"),
        ],
        1,
        4,
    );
    host.relay.set_faults(Faults {
        delay_ms: (0, 50),
        duplicate_per_mille: 200,
        reorder_per_mille: 200,
        ..Faults::default()
    });
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let mut ids = Vec::new();
    for title in ["a", "b", "c"] {
        ids.push(host.start_session(title).await.0);
    }
    host.settle().await;
    // Every session asks `r1`: the same request id in each, answered in each on its own.
    for id in &ids {
        host.send_command(
            0,
            MessageType::Answer,
            Some(id),
            json!({ "requestId": "r1", "text": "go" }),
        );
        assert_eq!(host.last_result(0)["outcome"], "accepted");
    }
    // The relay delays by up to 50 ms: each round lets what it holds arrive, and the controller
    // repairs what came out of order.
    for _ in 0..10 {
        host.settle().await;
        rig.exchange(&host).await;
        host.advance(60).await;
    }
    rig.reconcile(&host).await;

    for id in &ids {
        assert_eq!(state(&host, id), "done");
        assert_eq!(rig.view.events(id), stored(&host, id).as_slice(), "{id}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_with_session_a_and_the_request_id_of_b_is_refused() {
    let host = HostHarness::new(
        [
            Script::new().ask("ra", "a?").finish(),
            Script::new().ask("rb", "b?").finish(),
        ],
        1,
        4,
    );
    let (a, _task_a) = host.start_session("a").await;
    let (b, _task_b) = host.start_session("b").await;
    host.settle().await;

    host.send_command(
        0,
        MessageType::Answer,
        Some(&a),
        json!({ "requestId": "rb", "text": "x" }),
    );
    let result = host.last_result(0);
    assert_eq!(
        (result["outcome"].as_str(), result["reason"].as_str()),
        (Some("refused"), Some("notOpen"))
    );
    host.settle().await;
    assert_eq!(
        (state(&host, &a), state(&host, &b)),
        ("waiting".into(), "waiting".into())
    );
    assert!(host.launcher.agent(0).calls().is_empty());
    assert!(host.launcher.agent(1).calls().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_change_of_b_reaches_the_controller_while_a_long_history_of_a_is_served() {
    let long = (0..3 * MAX_PAGE_ITEMS as usize)
        .fold(Script::new(), |script, n| script.text(&format!("a {n}")))
        .finish();
    let host = HostHarness::new([long, Script::new().pause("p").finish()], 1, 4);
    let (a, task_a) = host.start_session("a").await;
    task_a.await.expect("a ends");
    host.deliver().await;
    // The controller comes later and has missed all of `a`; `b` starts after it came.
    host.advance(1_000).await;
    let mut rig = ControllerRig::new(&host, 0);
    rig.subscribe(&host, host.clock.now())
        .await
        .expect("subscribed");
    let (b, _task_b) = host.start_session("b").await;
    host.settle().await;

    // The first page of `a`'s history is asked for, and meanwhile `b` ends.
    rig.send(
        &host,
        MessageType::History,
        Some(&a),
        json!({ "after": 0, "limit": MAX_PAGE_ITEMS }),
    )
    .await
    .expect("sent");
    host.launcher.agent(1).release("p");
    host.settle().await;
    host.deliver().await;
    rig.pump();

    let latest_a = host.store.latest_seq(&a).expect("latest");
    assert!(
        rig.view.last_applied(&a) < latest_a,
        "the history of `a` is not through"
    );
    let last_b = rig.view.events(&b).last().expect("an event of b").clone();
    assert_eq!(
        (last_b.kind.as_str(), &last_b.body["state"]),
        ("state", &json!("done"))
    );

    rig.reconcile(&host).await;
    assert_eq!(rig.view.events(&a), stored(&host, &a).as_slice());
}

#[tokio::test(start_paused = true)]
async fn a_copy_made_by_the_agent_has_its_own_id_and_links_to_the_original() {
    let host = HostHarness::new([Script::new().text("first").finish()], 1, 4);
    let mut rig = ControllerRig::new(&host, 0);
    rig.connect(&host, 0).await.expect("connected");
    let (original, task) = host.start_session("original").await;
    task.await.expect("the original ends");
    host.launcher
        .push(Script::new().copy_of(&original).text("again").finish());
    let (copy, task) = host.start_session("copy").await;
    task.await.expect("the copy ends");
    rig.exchange(&host).await;

    assert_ne!(copy, original);
    assert_eq!(listed(&host, &copy)["parentId"], original);
    assert!(listed(&host, &original)["parentId"].is_null());
    let events = rig.view.events(&copy);
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds, ["created", "linked", "step", "state"]);
    assert_eq!(events[1].body, json!({ "parentId": original }));
}

#[tokio::test(start_paused = true)]
async fn the_limit_of_parallel_sessions_holds_across_sessions() {
    let held = || Script::new().pause("p").finish();
    let host = HostHarness::new([held(), held(), held()], 1, 2);
    host.start_by_command(0, "one").await;
    let second = host.start_by_command(0, "two").await;

    let start = json!({
        "project": crate::agent_host::testing::harness::PROJECT,
        "agent": "fake", "prompt": "three", "worktree": false,
    });
    host.send_command(0, MessageType::Start, None, start.clone());
    assert_eq!(host.last_result(0)["reason"], "limitReached");

    host.launcher.agent(1).release("p");
    host.settle().await;
    assert_eq!(state(&host, &second), "done");
    host.send_command(0, MessageType::Start, None, start);
    assert_eq!(host.last_result(0)["outcome"], "accepted");
}
