//! Nonce scoping, the high water mark, the command log and the pruning of old rows.

use super::*;

#[test]
fn a_nonce_is_scoped_to_its_sender() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    assert!(store.record_nonce(&key(1), "n", 100).expect("first"));
    assert!(!store.record_nonce(&key(1), "n", 100).expect("again"));
    assert!(store
        .record_nonce(&key(2), "n", 100)
        .expect("another sender"));
}

#[test]
fn a_nonce_is_removed_only_below_the_high_water_mark() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let tolerance = DEFAULT_SKEW_TOLERANCE_MS;
    store.record_nonce(&key(1), "n", 1_000).expect("nonce");

    store.raise_time(1_000 + tolerance).expect("raise");
    assert!(!store
        .record_nonce(&key(1), "n", 1_000)
        .expect("kept at the edge"));

    store.raise_time(1_000 + tolerance + 1).expect("raise");
    assert!(store.record_nonce(&key(1), "n", 1_000).expect("forgotten"));
}

#[test]
fn raise_time_never_lowers_the_mark() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    assert_eq!(store.raise_time(5_000).expect("raise"), 5_000);
    assert_eq!(store.raise_time(2_000).expect("lower"), 5_000);
    assert_eq!(store.time_high_water_ms().expect("mark"), 5_000);
}

#[test]
fn rolling_the_clock_back_after_pruning_does_not_revive_a_nonce() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let policy = Policy::default();
    let command = Envelope::new(Some(SESSION), 1, MessageType::Stop, 1_000, 2_000, json!({}));
    store
        .record_nonce(&key(1), &command.nonce, command.expires_at)
        .expect("nonce");

    // The clock moves a day on and the nonce is pruned ...
    let later = command.expires_at + DAY_MS;
    store.raise_time(later).expect("raise");
    assert!(store
        .record_nonce(&key(1), &command.nonce, command.expires_at)
        .expect("pruned"));

    // ... then the clock jumps back to the time of the command. The mark still says a day on, so
    // the command is expired at the effective time and cannot be run again.
    let clock_now = 1_500;
    let effective = clock_now.max(store.raise_time(clock_now).expect("mark"));
    assert_eq!(effective, later);
    assert_eq!(
        check(&command, MessageType::Stop, effective, &policy),
        Err(Reason::Expired)
    );
}

#[test]
fn a_command_log_row_is_written() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let first = store
        .log_command(
            100,
            &key(1),
            Some(SESSION),
            "answer",
            "refused",
            Some("notOpen"),
        )
        .expect("log");
    store
        .log_command(200, &key(2), None, "start", "accepted", None)
        .expect("log");

    let log = store.command_log().expect("rows");
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].id, first);
    assert_eq!(log[0].sender, key(1));
    assert_eq!(log[0].session_id.as_deref(), Some(SESSION));
    assert_eq!(
        (log[0].kind.as_str(), log[0].outcome.as_str()),
        ("answer", "refused")
    );
    assert_eq!(log[0].reason.as_deref(), Some("notOpen"));
    assert_eq!(
        (log[1].session_id.clone(), log[1].reason.clone()),
        (None, None)
    );
}

#[test]
fn prune_removes_old_results_and_read_only_log_rows_and_keeps_the_rest() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let old = 1_000;
    let result = |at: i64, command: &str| {
        store
            .append_result(
                &key(1),
                command,
                &json!({"of": "a", "outcome": "accepted"}),
                at,
                &mut |_| Ok(Vec::new()),
            )
            .expect("result");
    };
    result(old, "stop");
    result(old, "list");
    result(old + 31 * DAY_MS, "stop");
    for command in [
        "list",
        "resultHistory",
        "history",
        "output",
        "answer",
        "start",
        "stop",
    ] {
        store
            .log_command(old, &key(1), None, command, "accepted", None)
            .expect("log");
    }
    store
        .log_command(old + 31 * DAY_MS, &key(1), None, "list", "accepted", None)
        .expect("log");
    let event_seq = append_event(&store, "created", old, &[]);

    store.raise_time(old + 31 * DAY_MS).expect("raise");
    let pruned = store.prune().expect("prune");

    assert_eq!(pruned.results, 2, "both results older than 30 days");
    assert_eq!(pruned.log_rows, 4, "only the four read-only commands");
    let kept: Vec<_> = store
        .results_after(&key(1), 0, 10)
        .expect("results")
        .into_iter()
        .map(|r| r.seq)
        .collect();
    assert_eq!(kept, vec![3]);
    let log_kinds: Vec<_> = store
        .command_log()
        .expect("log")
        .into_iter()
        .map(|r| r.kind)
        .collect();
    assert_eq!(log_kinds, vec!["answer", "start", "stop", "list"]);
    assert_eq!(
        store.events_after(SESSION, 0, 10).expect("events").len(),
        usize::try_from(event_seq).expect("fits"),
        "an event is never pruned"
    );
}

#[test]
fn prune_removes_old_rows_of_ignored_messages() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let old = 1_000;
    for at in [old, old + 31 * DAY_MS] {
        store
            .log_command(at, &key(1), None, "event", "ignored", None)
            .expect("log");
    }

    store.raise_time(old + 31 * DAY_MS).expect("raise");
    let pruned = store.prune().expect("prune");

    assert_eq!(pruned.log_rows, 1, "only the row older than 30 days");
    let kept: Vec<_> = store
        .command_log()
        .expect("log")
        .into_iter()
        .map(|r| (r.at, r.outcome))
        .collect();
    assert_eq!(kept, vec![(old + 31 * DAY_MS, "ignored".to_owned())]);
}

#[test]
fn a_failed_transaction_leaves_nothing_behind() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    let failed: Result<(), StoreError> = store.transaction(|tx| {
        tx.record_nonce(&key(1), "n", 100)?;
        tx.log_command(1, &key(1), None, "stop", "accepted", None)?;
        Err(StoreError::Corrupt("on purpose"))
    });
    assert!(failed.is_err());
    assert!(store.record_nonce(&key(1), "n", 100).expect("not recorded"));
    assert!(store.command_log().expect("log").is_empty());
}
