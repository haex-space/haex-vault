//! Tests of keeping a toast and of the session it needs (spec 117 T015, research R3).

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::message_history::notify::APPENDED_CALLS;
use crate::message_history::session::{Clock, SessionEmitter};
use crate::message_history::types::{MessageHistoryEntry, MessageHistoryKind};
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::storage::query::Query;
use crate::vault_gate::VaultGate;

const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 24 * 60 * 60 * 1000;

struct Fixture {
    _dir: tempfile::TempDir,
    gate: VaultGate,
    db: VaultDb,
    device: Uuid,
    sessions: Sessions,
    now: Arc<AtomicI64>,
    events: Arc<Mutex<Vec<Option<String>>>>,
}

impl Fixture {
    fn new() -> Self {
        let (dir, db) = open_test_vault();
        let gate = VaultGate::new();
        let db = gate.vault_db(Arc::new(db)).unwrap();
        let device = db
            .read_blocking(|q| known_devices::list_devices(q))
            .unwrap()[0]
            .vault_device_uuid;
        Self {
            _dir: dir,
            gate,
            db,
            device,
            sessions: Sessions::new(),
            now: Arc::new(AtomicI64::new(NOW)),
            events: Arc::default(),
        }
    }

    async fn start(&self, every: Duration) -> String {
        let now = Arc::clone(&self.now);
        let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
        let events = Arc::clone(&self.events);
        let emit: SessionEmitter = Arc::new(move |token| events.lock().unwrap().push(token));
        self.sessions
            .start(&self.db, &self.gate, self.device, clock, every, emit)
            .await
    }

    async fn put(&self, toast: MessageHistoryToast) {
        let device = self.device;
        self.db
            .write(move |tx| store::upsert(tx, device, &toast))
            .await
            .unwrap();
    }

    async fn record(&self, session: &str, toast: MessageHistoryToast) -> Result<()> {
        record_for(
            &self.sessions,
            &self.db,
            session,
            toast,
            self.now.load(Ordering::SeqCst),
        )
        .await
    }

    async fn listed(&self) -> Vec<MessageHistoryEntry> {
        let query = MessageHistoryQuery {
            limit: MAX_LIMIT,
            ..MessageHistoryQuery::default()
        };
        list(&self.db, self.device, query, NOW - 40 * DAY)
            .await
            .unwrap()
            .entries
    }

    async fn keys(&self) -> Vec<String> {
        self.listed().await.into_iter().map(|e| e.key).collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // The timer runs on Tauri's shared runtime, which outlives this test's Tokio runtime.
        // Stop it before the temporary vault is removed.
        self.sessions.end();
    }
}

fn toast(id: &str, at: i64) -> MessageHistoryToast {
    MessageHistoryToast {
        id: id.to_owned(),
        kind: MessageHistoryKind::Warning,
        title: format!("title {id}"),
        description: None,
        origin: "Einstellungen".to_owned(),
        first_at: at,
        last_at: at,
        repeats: 1,
    }
}

#[tokio::test]
async fn a_toast_with_the_session_token_is_written_and_old_rows_pruned() {
    let f = Fixture::new();
    let token = f.start(PRUNE_EVERY_IN_TESTS).await;
    f.put(toast("stale", NOW - 31 * DAY)).await;
    let before = APPENDED_CALLS.load(Ordering::SeqCst);

    f.record(&token, toast("fresh", NOW - 10)).await.unwrap();

    assert_eq!(
        f.keys().await,
        ["fresh"],
        "written, and the stale row pruned"
    );
    assert!(
        APPENDED_CALLS.load(Ordering::SeqCst) > before,
        "the open page hears of it"
    );
}

#[tokio::test]
async fn a_toast_with_another_or_no_token_writes_nothing_and_is_no_error() {
    let f = Fixture::new();
    f.record("no-session", toast("before", NOW))
        .await
        .expect("no error before the unlock");
    let token = f.start(PRUNE_EVERY_IN_TESTS).await;
    f.record("another", toast("other", NOW))
        .await
        .expect("no error for another token");
    f.record("", toast("empty", NOW)).await.expect("no error");
    assert!(f.keys().await.is_empty());
    f.record(&token, toast("mine", NOW)).await.unwrap();
    assert_eq!(f.keys().await, ["mine"]);
}

#[tokio::test]
async fn the_unlock_prunes_once() {
    let f = Fixture::new();
    f.put(toast("stale", NOW - 31 * DAY)).await;
    f.put(toast("kept", NOW - DAY)).await;
    f.start(PRUNE_EVERY_IN_TESTS).await;
    assert_eq!(f.keys().await, ["kept"]);
}

#[tokio::test]
async fn the_timer_prunes_a_row_that_passed_30_days_while_no_toast_came() {
    let f = Fixture::new();
    f.start(Duration::from_millis(30)).await;
    f.put(toast("aging", NOW - 30 * DAY + 1_000)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(f.keys().await, ["aging"], "not yet 30 days old");

    // Two seconds pass on the test clock; no toast is written.
    f.now.fetch_add(2_000, Ordering::SeqCst);
    let mut waited = 0;
    while !f.keys().await.is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
        waited += 20;
        assert!(waited < 5_000, "the timer did not prune");
    }
}

#[tokio::test]
async fn the_session_does_not_need_the_diagnostic_log_and_ends_at_the_close() {
    let f = Fixture::new();
    // Nothing here attaches the diagnostic log: the session stands on its own (the log folder may
    // be unwritable, FR-014).
    let token = f.start(Duration::from_millis(30)).await;
    assert_eq!(f.sessions.token().as_deref(), Some(token.as_str()));
    assert_eq!(f.sessions.device(), Some(f.device));
    f.record(&token, toast("kept", NOW)).await.unwrap();
    assert_eq!(f.keys().await, ["kept"]);

    f.sessions.end();
    assert_eq!(f.sessions.token(), None);
    assert_eq!(*f.events.lock().unwrap(), [Some(token.clone()), None]);
    f.record(&token, toast("late", NOW)).await.unwrap();
    assert_eq!(
        f.keys().await,
        ["kept"],
        "a toast after the close is dropped"
    );

    // The timer stopped with the session: an old row stays until the next unlock.
    f.put(toast("old", NOW - 31 * DAY)).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let rows: i64 =
        f.db.read(|q| {
            Ok(q.query_row(
                "SELECT COUNT(*) FROM haex_message_history_no_sync",
                &[],
                |r| r.get(0),
            )?
            .unwrap_or(0))
        })
        .await
        .unwrap();
    assert_eq!(rows, 2);
    f.sessions.end();
    assert_eq!(
        f.events.lock().unwrap().len(),
        2,
        "a second end announces nothing"
    );
}

#[tokio::test]
async fn a_new_session_replaces_the_token_of_the_last() {
    let f = Fixture::new();
    let first = f.start(PRUNE_EVERY_IN_TESTS).await;
    let second = f.start(PRUNE_EVERY_IN_TESTS).await;
    assert_ne!(first, second);
    assert_eq!(
        *f.events.lock().unwrap(),
        [Some(first.clone()), None, Some(second.clone())]
    );
    f.record(&first, toast("old-token", NOW)).await.unwrap();
    assert!(f.keys().await.is_empty());
}

#[tokio::test]
async fn an_empty_or_overlong_id_is_refused() {
    let f = Fixture::new();
    let token = f.start(PRUNE_EVERY_IN_TESTS).await;
    assert!(f.record(&token, toast("", NOW)).await.is_err());
    assert!(f
        .record(&token, toast(&"x".repeat(129), NOW))
        .await
        .is_err());
}

#[tokio::test]
async fn a_page_is_clamped_and_says_whether_more_remain() {
    let f = Fixture::new();
    for n in 0..5 {
        f.put(toast(&format!("t{n}"), NOW - 100 + n)).await;
    }
    let query = |limit| MessageHistoryQuery {
        limit,
        ..MessageHistoryQuery::default()
    };
    let page = list(&f.db, f.device, query(0), NOW).await.unwrap();
    assert_eq!(page.entries.len(), 1, "a limit of 0 is 1");
    assert!(page.more);
    assert!(page.log_readable);
    let page = list(&f.db, f.device, query(5), NOW).await.unwrap();
    assert_eq!(page.entries.len(), 5);
    assert!(!page.more);
    let newer = MessageHistoryQuery {
        newer_than: Some(page.entries[3].cursor()),
        limit: 1,
        ..MessageHistoryQuery::default()
    };
    let page = list(&f.db, f.device, newer, NOW).await.unwrap();
    let keys: Vec<&str> = page.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, ["t2"], "nearest first");
    assert!(page.more, "t3 and t4 remain");
    let logs_only = MessageHistoryQuery {
        sources: vec![MessageHistorySource::Log],
        limit: 10,
        ..MessageHistoryQuery::default()
    };
    assert!(list(&f.db, f.device, logs_only, NOW)
        .await
        .unwrap()
        .entries
        .is_empty());
}

/// Long enough that the timer never runs within a test.
const PRUNE_EVERY_IN_TESTS: Duration = Duration::from_secs(3_600);
