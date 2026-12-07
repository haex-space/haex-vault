use serde_json::json;

use crate::agent_host::testing::harness::HostHarness;

fn kinds(host: &HostHarness, id: &str) -> Vec<String> {
    host.store
        .events_after(id, 0, u32::MAX)
        .expect("the events")
        .into_iter()
        .map(|event| event.kind)
        .collect()
}

fn parent_of(host: &HostHarness, id: &str) -> Option<String> {
    host.store
        .transaction(|tx| tx.session(id))
        .expect("the store")
        .expect("the session")
        .parent_id
}

/// The last event of session `id`: its type and body.
fn last(host: &HostHarness, id: &str) -> (String, serde_json::Value) {
    let event = host
        .store
        .events_after(id, 0, u32::MAX)
        .expect("the events")
        .pop()
        .expect("an event");
    (event.kind, event.body)
}

#[tokio::test(start_paused = true)]
async fn the_first_copy_line_sets_the_parent_and_appends_linked() {
    let host = HostHarness::new([], 1, 4);
    let original = host.create_session("original");
    let copy = host.create_session("copy");

    host.sessions.record_copy(&copy, &original).expect("taken");

    assert_eq!(parent_of(&host, &copy), Some(original.clone()));
    assert_eq!(kinds(&host, &copy), ["created", "linked"]);
    assert_eq!(last(&host, &copy).1, json!({ "parentId": original }));
}

#[tokio::test(start_paused = true)]
async fn a_copy_line_that_cannot_be_taken_is_a_raw_step_and_changes_no_parent() {
    let host = HostHarness::new([], 1, 4);
    let a = host.create_session("a");
    let b = host.create_session("b");
    let c = host.create_session("c");
    host.sessions.record_copy(&b, &a).expect("b is a copy of a");

    // An unknown parent, the session itself, a second line, and a link that would be a cycle.
    for (id, parent) in [
        (&c, "nothing"),
        (&c, c.as_str()),
        (&b, c.as_str()),
        (&a, b.as_str()),
    ] {
        let before = parent_of(&host, id);
        host.sessions.record_copy(id, parent).expect("recorded");
        assert_eq!(parent_of(&host, id), before, "{id} -> {parent}");
        let (kind, body) = last(&host, id);
        assert_eq!(
            (kind.as_str(), body["kind"].as_str()),
            ("step", Some("raw"))
        );
        assert!(body["text"].as_str().expect("a text").contains(parent));
    }
    assert_eq!(parent_of(&host, &a), None);
}

#[tokio::test(start_paused = true)]
async fn a_link_to_an_ancestor_of_a_copy_is_a_cycle_too() {
    let host = HostHarness::new([], 1, 4);
    let a = host.create_session("a");
    let b = host.create_session("b");
    let c = host.create_session("c");
    host.sessions.record_copy(&b, &a).expect("b is a copy of a");
    host.sessions.record_copy(&c, &b).expect("c is a copy of b");

    host.sessions.record_copy(&a, &c).expect("recorded");
    assert_eq!(
        parent_of(&host, &a),
        None,
        "a cannot descend from its own copy"
    );
    assert_eq!(kinds(&host, &a), ["created", "step"]);
}
