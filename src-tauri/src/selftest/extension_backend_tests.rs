//! The real backend of an extension that delivers suites (spec 111 T046): the call of its tool
//! through the frame, and the raw read and delete of its table of results.

// The tests create the extension's table and fill it on the raw connection of a migrated vault.
#![allow(clippy::disallowed_methods)]

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use haex_crdt::rusqlite::params;
use serde_json::json;
use uuid::Uuid;

use super::extension_backend::{input, outcome_of, VaultExtensionBackend};
use super::extension_discovery::TestExtension;
use super::extension_suite::{ExtensionBackend, FailureKind};
use super::test_support::test_extension;
use crate::chat::tools::ToolResult;
use crate::extensions::agent_tools::slot::McpLink;
use crate::extensions::agent_tools::test_support::serve_json;
use crate::extensions::agent_tools::tool::Links;
use crate::extensions::bridge::frames::{FrameRegistry, FrameSession};
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::{VaultDb, VaultGate};

const TABLE: &str = "k__selftest__selftest_results_no_sync";

/// A frame of the test extension (tools `echo`, `slow` and `fail`).
struct TestLinks {
    session: Arc<FrameSession>,
    _frames: FrameRegistry,
}

#[async_trait]
impl Links for TestLinks {
    async fn open(&self, _: Uuid) -> Result<(Arc<FrameSession>, Arc<McpLink>), String> {
        let to_haex = Arc::clone(&self.session);
        let to_extension = serve_json(move |message| to_haex.mcp.deliver(message));
        let link = self
            .session
            .mcp
            .link(to_extension)
            .await
            .map_err(|e| e.to_string())?;
        Ok((Arc::clone(&self.session), link))
    }
}

fn frame() -> Arc<dyn Links> {
    let frames = FrameRegistry::default();
    let session = frames.open(Uuid::new_v4(), Uuid::new_v4(), "tab-1");
    Arc::new(TestLinks {
        session,
        _frames: frames,
    })
}

struct NoFrame;

#[async_trait]
impl Links for NoFrame {
    async fn open(&self, _: Uuid) -> Result<(Arc<FrameSession>, Arc<McpLink>), String> {
        Err("no frame of the extension could be opened".to_owned())
    }
}

fn extension(tool: &str) -> TestExtension {
    test_extension(tool)
}

fn vault() -> (tempfile::TempDir, VaultDb) {
    let (dir, db) = open_test_vault();
    let db = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    db.database()
        .with_connection(|conn| {
            conn.execute_batch(&format!(
                "CREATE TABLE \"{TABLE}\" (run_id TEXT, seq INTEGER, suite TEXT, check_id TEXT, \
                 name TEXT, outcome TEXT, duration_ms INTEGER, detail TEXT, value REAL, unit TEXT, \
                 target REAL);"
            ))?;
            Ok(())
        })
        .expect("raw write");
    (dir, db)
}

fn backend(db: &VaultDb) -> VaultExtensionBackend {
    VaultExtensionBackend::new(db.clone(), Arc::new(NoFrame), extension("selftest_run"))
}

fn insert(db: &VaultDb, run_id: &str, seq: i64, detail: &str) {
    let (run_id, detail) = (run_id.to_owned(), detail.to_owned());
    db.database()
        .with_connection(|conn| {
            conn.execute(
                &format!(
                    "INSERT INTO \"{TABLE}\" (run_id, seq, suite, check_id, name, outcome, \
                     duration_ms, detail) VALUES (?1, ?2, 'files', ?3, 'Check', 'passed', 4, ?4)"
                ),
                params![run_id, seq, format!("files.c{seq}"), detail],
            )?;
            Ok(())
        })
        .expect("raw write");
}

#[tokio::test]
async fn the_rows_of_the_run_are_read_in_order_and_the_rows_of_another_run_are_left() {
    let (_dir, db) = vault();
    insert(&db, "run-1", 2, "b");
    insert(&db, "run-1", 1, "a");
    insert(&db, "run-2", 1, "other");

    let raw = backend(&db).read_rows("run-1", 10).await.expect("read");

    assert_eq!(raw.omitted, 0);
    assert_eq!(
        raw.rows.iter().map(|r| r.seq).collect::<Vec<_>>(),
        [Some(1), Some(2)]
    );
    assert_eq!(raw.rows[0].check_id.as_deref(), Some("files.c1"));
    assert_eq!(raw.rows[0].detail.as_deref(), Some("a"));
    assert_eq!(raw.rows[0].duration_ms, Some(4));
}

#[tokio::test]
async fn rows_over_the_limit_are_counted_not_read() {
    let (_dir, db) = vault();
    for seq in 1..=5 {
        insert(&db, "run-1", seq, "x");
    }

    let raw = backend(&db).read_rows("run-1", 3).await.expect("read");

    assert_eq!(raw.rows.len(), 3);
    assert_eq!(raw.omitted, 2);
}

#[tokio::test]
async fn a_value_of_the_wrong_kind_reads_as_missing_not_as_an_error() {
    let (_dir, db) = vault();
    db.database()
        .with_connection(|conn| {
            conn.execute(
                &format!(
                    "INSERT INTO \"{TABLE}\" (run_id, seq, suite, check_id, name, outcome, \
                     duration_ms, value) VALUES ('run-1', 'one', x'00', NULL, 'Check', 'passed', 'slow', 3)"
                ),
                [],
            )?;
            Ok(())
        })
        .expect("raw write");

    let raw = backend(&db).read_rows("run-1", 10).await.expect("read");

    let row = &raw.rows[0];
    assert_eq!(row.seq, None);
    assert_eq!(row.suite, None);
    assert_eq!(row.check_id, None);
    assert_eq!(row.duration_ms, None);
    assert_eq!(row.value, Some(3.0), "a whole number is a number");
}

#[tokio::test]
async fn a_long_text_is_read_only_a_little_past_its_limit() {
    let (_dir, db) = vault();
    insert(&db, "run-1", 1, &"d".repeat(100_000));

    let raw = backend(&db).read_rows("run-1", 10).await.expect("read");

    let detail = raw.rows[0].detail.as_deref().expect("detail");
    assert_eq!(detail.chars().count(), 8 * 1024 + 1);
}

#[tokio::test]
async fn a_text_keeps_what_follows_an_embedded_nul() {
    let (_dir, db) = vault();
    insert(&db, "run-1", 1, "before\0after");

    let raw = backend(&db).read_rows("run-1", 10).await.expect("read");

    assert_eq!(raw.rows[0].detail.as_deref(), Some("before\0after"));
}

#[tokio::test]
async fn a_table_created_in_another_case_is_read_and_emptied() {
    let (_dir, db) = vault();
    let upper = TABLE.to_ascii_uppercase();
    db.database()
        .with_connection(|conn| {
            conn.execute_batch(&format!(
                "ALTER TABLE \"{TABLE}\" RENAME TO renamed; ALTER TABLE renamed RENAME TO \"{upper}\";"
            ))?;
            Ok(())
        })
        .expect("raw write");
    insert(&db, "run-1", 1, "a");

    let raw = backend(&db).read_rows("run-1", 10).await.expect("read");
    assert_eq!(raw.rows.len(), 1);
    backend(&db).delete_rows("run-1").await.expect("delete");

    let raw = backend(&db).read_rows("run-1", 10).await.expect("read");
    assert!(raw.rows.is_empty());
}

#[tokio::test]
async fn an_extension_that_never_created_its_table_has_no_rows() {
    let (dir, db) = open_test_vault();
    let db = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let _keep = dir;

    let raw = backend(&db).read_rows("run-1", 10).await.expect("read");
    assert!(raw.rows.is_empty() && raw.omitted == 0);
    backend(&db).delete_rows("run-1").await.expect("delete");
}

#[tokio::test]
async fn deleting_takes_every_row_of_the_run_and_leaves_the_others() {
    let (_dir, db) = vault();
    insert(&db, "run-1", 1, "a");
    insert(&db, "run-1", 1, "duplicate");
    insert(&db, "run-2", 1, "other");

    backend(&db).delete_rows("run-1").await.expect("delete");

    assert!(backend(&db)
        .read_rows("run-1", 10)
        .await
        .expect("read")
        .rows
        .is_empty());
    assert_eq!(
        backend(&db)
            .read_rows("run-2", 10)
            .await
            .expect("read")
            .rows
            .len(),
        1
    );
}

fn answer(data: &str) -> ToolResult {
    ToolResult::ok(json!({ "extension": "Self-test", "data": data }).to_string())
}

fn failure(code: &str, message: &str) -> ToolResult {
    ToolResult::error(
        json!({ "extension": "Self-test", "error": code, "message": message }).to_string(),
    )
}

#[test]
fn an_answer_that_says_done_is_a_good_call_and_so_is_one_that_says_nothing_usable() {
    assert!(outcome_of(&answer(r#"{"done":true,"count":3}"#)).is_ok());
    assert!(outcome_of(&answer("finished")).is_ok());
}

#[test]
fn an_answer_that_says_it_is_not_done_is_a_failed_call() {
    let failed = outcome_of(&answer(r#"{"done":false,"count":1}"#)).unwrap_err();
    assert_eq!(failed.kind, FailureKind::Failed);
    assert!(failed.message.contains("not done"), "{}", failed.message);
}

#[test]
fn the_codes_of_a_failed_call_tell_a_frame_that_did_not_start_from_a_deadline_and_a_failure() {
    let kind = |code: &str| outcome_of(&failure(code, "why")).expect_err(code).kind;
    assert_eq!(kind("extension_unavailable"), FailureKind::NotStarted);
    assert_eq!(kind("tool_unavailable"), FailureKind::NotStarted);
    assert_eq!(kind("timeout"), FailureKind::TimedOut);
    assert_eq!(kind("call_failed"), FailureKind::Failed);
    assert_eq!(kind("cancelled"), FailureKind::Failed);
    assert_eq!(
        outcome_of(&failure("timeout", "the extension did not answer in time"))
            .unwrap_err()
            .message,
        "the extension did not answer in time"
    );
}

#[test]
fn an_error_the_extension_itself_reports_is_a_failed_call_with_its_text() {
    let reported = ToolResult::error(
        json!({ "extension": "Self-test", "data": "the stream ended early" }).to_string(),
    );
    let failed = outcome_of(&reported).unwrap_err();
    assert_eq!(failed.kind, FailureKind::Failed);
    assert_eq!(failed.message, "the stream ended early");
}

#[tokio::test]
async fn a_frame_that_cannot_be_opened_is_a_call_that_did_not_start() {
    let (_dir, db) = vault();
    let failed = backend(&db)
        .call("run-1", "files", Duration::from_secs(5))
        .await
        .unwrap_err();
    assert_eq!(failed.kind, FailureKind::NotStarted);
    assert!(failed.message.contains("no frame"), "{}", failed.message);
}

#[tokio::test]
async fn a_tool_that_fails_is_a_failed_call() {
    let (_dir, db) = vault();
    let backend = VaultExtensionBackend::new(db, frame(), extension("fail"));
    let failed = backend
        .call("run-1", "files", Duration::from_secs(5))
        .await
        .unwrap_err();
    assert_eq!(failed.kind, FailureKind::Failed);
}

#[test]
fn the_input_names_the_run_the_suite_the_deadline_and_the_files_when_there_are_any() {
    let none = input(
        "run-1",
        "files",
        Duration::from_secs(120),
        &Default::default(),
    );
    assert_eq!(
        none,
        json!({ "runId": "run-1", "suite": "files", "deadlineMs": 120_000 })
    );

    let files = [(
        "data".to_owned(),
        "/tmp/haex-selftest-run-1/data.bin".to_owned(),
    )]
    .into();
    let with = input("run-1", "files", Duration::from_secs(120), &files);
    assert_eq!(with["files"]["data"], "/tmp/haex-selftest-run-1/data.bin");
}
