//! Numbering, sealing, concurrent appends and reopening of the events of a session.

use super::*;

#[test]
fn an_event_gets_the_next_number_of_its_session_and_one_outbox_row_per_controller() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let controllers = [key(1), key(2)];

    assert_eq!(append_event(&store, "created", 10, &controllers), 1);
    assert_eq!(append_event(&store, "step", 20, &controllers), 2);
    let other = store
        .append_event(
            "another-session",
            "created",
            &json!({}),
            30,
            &controllers,
            &mut seal_of,
        )
        .expect("other session");
    assert_eq!(other, 1, "each session counts from 1");

    let outbox = store.outbox_due(i64::MAX, 100).expect("outbox");
    let of_session: Vec<_> = outbox
        .iter()
        .filter(|row| row.session_id == SESSION)
        .collect();
    assert_eq!(of_session.len(), 4, "two events for two controllers");
    assert!(of_session
        .iter()
        .any(|row| row.seq == 2 && row.recipient == key(2) && row.sealed == b"sealed 2 for 2"));
    assert_eq!(store.latest_seq(SESSION).expect("latest"), 2);
    assert_eq!(store.latest_seq("unknown").expect("latest"), 0);
}

#[test]
fn a_failed_seal_stores_nothing_and_uses_no_number() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let failed = store.append_event(
        SESSION,
        "created",
        &json!({}),
        10,
        &[key(1)],
        &mut |_, _| Err("no".to_owned()),
    );
    assert!(matches!(failed, Err(StoreError::Seal(_))));
    assert_eq!(store.latest_seq(SESSION).expect("latest"), 0);
    assert!(store.outbox_due(i64::MAX, 10).expect("outbox").is_empty());
    assert_eq!(
        append_event(&store, "created", 20, &[key(1)]),
        1,
        "number 1 is still free"
    );
}

#[test]
fn fifty_concurrent_appends_to_one_session_leave_a_sequence_without_a_gap() {
    let dir = TempDir::new().expect("temp dir");
    let store = Arc::new(open(&dir));
    let workers: Vec<_> = (0..50)
        .map(|n| {
            let store = Arc::clone(&store);
            std::thread::spawn(move || append_event(&store, "step", n, &[key(1)]))
        })
        .collect();
    let mut numbers: Vec<u64> = workers
        .into_iter()
        .map(|worker| worker.join().expect("join"))
        .collect();
    numbers.sort_unstable();
    assert_eq!(numbers, (1..=50).collect::<Vec<u64>>());
    let stored: Vec<u64> = store
        .events_after(SESSION, 0, 100)
        .expect("events")
        .iter()
        .map(|event| event.seq)
        .collect();
    assert_eq!(stored, (1..=50).collect::<Vec<u64>>());
}

#[test]
fn events_after_honours_after_and_limit() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    for n in 0..10 {
        append_event(&store, "step", n, &[]);
    }
    let page = store.events_after(SESSION, 3, 4).expect("page");
    assert_eq!(
        page.iter().map(|e| e.seq).collect::<Vec<_>>(),
        vec![4, 5, 6, 7]
    );
    assert_eq!(page[0].kind, "step");
    assert_eq!(page[0].body, json!({"n": 3}));
    assert!(store
        .events_after(SESSION, 10, 4)
        .expect("past the end")
        .is_empty());
}

#[test]
fn nothing_is_lost_when_the_store_is_closed_and_opened_again() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    append_event(&store, "created", 10, &[key(1)]);
    append_result(
        &store,
        &key(1),
        "start",
        json!({"of": "n", "outcome": "accepted"}),
    );
    store.record_nonce(&key(1), "nonce", 500).expect("nonce");
    drop(store);

    let store = open(&dir);
    assert_eq!(
        append_event(&store, "step", 20, &[key(1)]),
        2,
        "the number is not reused"
    );
    assert_eq!(
        append_result(
            &store,
            &key(1),
            "stop",
            json!({"of": "m", "outcome": "accepted"})
        ),
        2
    );
    assert!(
        !store.record_nonce(&key(1), "nonce", 500).expect("nonce"),
        "the nonce is known"
    );
}
