//! Numbering and recovery of the sealed results kept for each recipient.

use super::*;

#[test]
fn results_are_numbered_for_each_recipient() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let body = json!({"of": "a", "outcome": "accepted"});
    assert_eq!(append_result(&store, &key(1), "stop", body.clone()), 1);
    assert_eq!(append_result(&store, &key(1), "stop", body.clone()), 2);
    assert_eq!(
        append_result(&store, &key(2), "stop", body),
        1,
        "another controller counts alone"
    );
}

#[test]
fn a_result_body_is_stored_with_its_number_before_it_is_published() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let body = json!({"of": "a", "outcome": "accepted", "data": {"session": SESSION}});
    let seq = append_result(&store, &key(1), "start", body.clone());

    let kept = store.results_after(&key(1), 0, 10).expect("results");
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].seq, kept[0].command_type.as_str()), (seq, "start"));
    assert_eq!(kept[0].body, body);
    let outbox = store.outbox_due(i64::MAX, 10).expect("outbox");
    assert_eq!(outbox.len(), 1);
    assert_eq!((outbox[0].session_id.as_str(), outbox[0].seq), ("", seq));
}

#[test]
fn a_result_body_remains_recoverable_after_the_relay_took_its_message() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let body = json!({"of": "a", "outcome": "accepted"});
    let seq = append_result(&store, &key(1), "stop", body.clone());
    store.outbox_done("", seq, &key(1)).expect("done");

    assert!(store.outbox_due(i64::MAX, 10).expect("outbox").is_empty());
    let kept = store.results_after(&key(1), seq - 1, 10).expect("results");
    assert_eq!(
        kept.iter().map(|r| &r.body).collect::<Vec<_>>(),
        vec![&body]
    );
}

#[test]
fn a_read_only_result_keeps_only_its_outcome_and_its_cursor() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let page = |name: &str, cursor: serde_json::Value| json!({"of": "a", "outcome": "accepted", "data": {"items": [1, 2, 3], name: cursor}});
    append_result(&store, &key(1), "list", page("nextCursor", json!("c1")));
    append_result(
        &store,
        &key(1),
        "resultHistory",
        page("nextAfter", json!(7)),
    );
    append_result(
        &store,
        &key(1),
        "history",
        json!({"of": "a", "outcome": "accepted", "data": {"events": [1]}}),
    );
    append_result(
        &store,
        &key(1),
        "output",
        json!({"of": "a", "outcome": "refused", "reason": "notOpen", "data": {"bytes": "AAAA"}}),
    );

    let bodies: Vec<_> = store
        .results_after(&key(1), 0, 10)
        .expect("results")
        .into_iter()
        .map(|r| r.body)
        .collect();
    assert_eq!(
        bodies[0],
        json!({"of": "a", "outcome": "accepted", "data": {"nextCursor": "c1"}})
    );
    assert_eq!(
        bodies[1],
        json!({"of": "a", "outcome": "accepted", "data": {"nextAfter": 7}})
    );
    assert_eq!(bodies[2], json!({"of": "a", "outcome": "accepted"}));
    assert_eq!(
        bodies[3],
        json!({"of": "a", "outcome": "refused", "reason": "notOpen"})
    );
}
