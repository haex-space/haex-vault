use std::sync::Arc;

use haex_crdt::rusqlite::Connection;
use serde_json::json;
use tempfile::TempDir;

use super::{Store, StoreError};
use crate::agent_host::host::store_schema::{SCHEMA_VERSION, TABLE_NAMES};
use crate::agent_host::protocol::envelope::{Envelope, MessageType, Reason};
use crate::agent_host::protocol::limits::DEFAULT_SKEW_TOLERANCE_MS;
use crate::agent_host::protocol::seal::PeerKey;
use crate::agent_host::protocol::validity::{check, Policy};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const SESSION: &str = "11111111-1111-4111-8111-111111111111";

fn key(byte: u8) -> PeerKey {
    PeerKey([byte; 32])
}

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("host.db"), DEFAULT_SKEW_TOLERANCE_MS).expect("open the store")
}

/// A sealed message that names its recipient and number, so a test can tell the rows apart.
fn seal_of(seq: u64, recipient: &PeerKey) -> Result<Vec<u8>, String> {
    Ok(format!("sealed {seq} for {}", recipient.0[0]).into_bytes())
}

fn append_event(store: &Store, kind: &str, now_ms: i64, recipients: &[PeerKey]) -> u64 {
    store
        .append_event(
            SESSION,
            kind,
            &json!({"n": now_ms}),
            now_ms,
            recipients,
            &mut seal_of,
        )
        .expect("append an event")
}

fn append_result(
    store: &Store,
    recipient: &PeerKey,
    command: &str,
    body: serde_json::Value,
) -> u64 {
    store
        .append_result(recipient, command, &body, 1_000, &mut |seq| {
            Ok(format!("result {seq}").into_bytes())
        })
        .expect("append a result")
}

#[test]
fn the_tables_of_the_data_model_are_created_and_the_version_is_in_meta() {
    let dir = TempDir::new().expect("temp dir");
    let store = open(&dir);
    assert_eq!(store.schema_version().expect("version"), SCHEMA_VERSION);
    drop(store);

    let raw = Connection::open(dir.path().join("host.db")).expect("open raw");
    for table in TABLE_NAMES {
        let found: i64 = raw
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .expect("count");
        assert_eq!(found, 1, "table {table}");
    }
    for index in ["nonces_expires_at", "outbox_next_try_at"] {
        let found: i64 = raw
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                [index],
                |row| row.get(0),
            )
            .expect("count");
        assert_eq!(found, 1, "index {index}");
    }
}

#[test]
fn the_file_is_in_wal_mode() {
    let dir = TempDir::new().expect("temp dir");
    drop(open(&dir));
    let raw = Connection::open(dir.path().join("host.db")).expect("open raw");
    let mode: String = raw
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .expect("mode");
    assert_eq!(mode, "wal");
}

#[test]
fn a_store_of_another_schema_version_is_not_opened() {
    let dir = TempDir::new().expect("temp dir");
    drop(open(&dir));
    let raw = Connection::open(dir.path().join("host.db")).expect("open raw");
    raw.execute(
        "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
        [],
    )
    .expect("update");
    drop(raw);
    let reopened = Store::open(&dir.path().join("host.db"), DEFAULT_SKEW_TOLERANCE_MS);
    assert!(matches!(
        reopened,
        Err(StoreError::SchemaVersion { found: 99 })
    ));
}

#[test]
fn the_skew_tolerance_is_written_once_and_another_value_is_rejected() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("host.db");
    let store = Store::open(&path, 30_000).expect("create with 30 s");
    assert_eq!(store.skew_tolerance_ms().expect("tolerance"), 30_000);
    drop(store);

    let larger = Store::open(&path, 10 * 60_000);
    assert!(matches!(
        larger,
        Err(StoreError::SkewTolerance {
            stored: 30_000,
            requested: 600_000
        })
    ));
    let same = Store::open(&path, 30_000).expect("the same value reopens");
    assert_eq!(same.skew_tolerance_ms().expect("tolerance"), 30_000);
}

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
