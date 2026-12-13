//! Runs and results of the self-test in `selftest_runs_no_sync` and `selftest_results_no_sync`
//! (spec 111 data-model). Nothing here touches a table that syncs.
//!
//! Every write asks the write barrier of spec 112 for the kind `self-test` first, so a deletion of
//! the kind never races a run that is still writing results.

use haex_crdt::rusqlite::{self, params, Connection};
use haex_crdt::CrdtTransaction;
use serde::Serialize;
use ts_rs::TS;

use super::KIND;
use crate::error::HaexError;
use crate::local_data::{barrier, KindId};
use crate::storage::query::Query;

/// A run when it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRun {
    pub run_id: String,
    pub started_at_ms: i64,
    /// `published` or `custom`; fixed at the start.
    pub vault_kind: String,
}

/// A run as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRow {
    pub run_id: String,
    pub started_at_ms: i64,
    pub ended_at_ms: Option<i64>,
    /// `running`, `done`, `stopped` or `interrupted`.
    pub state: String,
    pub vault_kind: String,
    pub summary_json: Option<String>,
    pub environment_json: Option<String>,
    pub report_file: Option<String>,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEnd {
    pub ended_at_ms: i64,
    pub state: String,
    pub summary_json: Option<String>,
    pub environment_json: Option<String>,
}

/// One result of a run.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultRow {
    pub seq: i64,
    pub suite: String,
    pub check_id: String,
    pub name: String,
    pub outcome: String,
    pub duration_ms: i64,
    pub detail: Option<String>,
    pub tried: Option<String>,
    pub value: Option<f64>,
    pub unit: Option<String>,
    pub target: Option<f64>,
    pub judged: bool,
    /// `app`, or the id of the extension that delivered the result.
    pub source: String,
}

/// A run in the list, with the space its rows take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct RunSummary {
    pub run_id: String,
    #[ts(type = "number")]
    pub started_at_ms: i64,
    pub state: String,
    pub vault_kind: String,
    #[ts(type = "number")]
    pub bytes: i64,
}

const RUN_COLUMNS: &str = "run_id, started_at_ms, ended_at_ms, state, vault_kind, summary_json, \
                           environment_json, report_file";
const RESULT_COLUMNS: &str = "seq, suite, check_id, name, outcome, duration_ms, detail, tried, \
                              value, unit, target, judged, source";

/// Refuses while the kind `self-test` is being deleted.
fn writers_allowed() -> haex_crdt::Result<()> {
    let kind = KindId::new(KIND);
    if barrier::writers_allowed(&kind) {
        return Ok(());
    }
    Err(HaexError::LocalDataBusy {
        kind_id: KIND.to_owned(),
        reason: "the self-test results are being deleted".to_owned(),
    }
    .into())
}

/// Writes a run in state `running`.
pub fn insert_run(tx: &mut CrdtTransaction<'_>, run: &NewRun) -> haex_crdt::Result<()> {
    writers_allowed()?;
    tx.execute(
        "INSERT INTO selftest_runs_no_sync (run_id, started_at_ms, state, vault_kind) \
         VALUES (?1, ?2, 'running', ?3)",
        params![run.run_id, run.started_at_ms, run.vault_kind],
    )?;
    Ok(())
}

/// Writes how a run ended.
pub fn finish_run(
    tx: &mut CrdtTransaction<'_>,
    run_id: &str,
    end: &RunEnd,
) -> haex_crdt::Result<()> {
    writers_allowed()?;
    tx.execute(
        "UPDATE selftest_runs_no_sync \
         SET ended_at_ms = ?2, state = ?3, summary_json = ?4, environment_json = ?5 \
         WHERE run_id = ?1",
        params![
            run_id,
            end.ended_at_ms,
            end.state,
            end.summary_json,
            end.environment_json
        ],
    )?;
    Ok(())
}

/// Notes the file a report was saved to.
pub fn set_report_file(
    tx: &mut CrdtTransaction<'_>,
    run_id: &str,
    path: &str,
) -> haex_crdt::Result<()> {
    writers_allowed()?;
    tx.execute(
        "UPDATE selftest_runs_no_sync SET report_file = ?2 WHERE run_id = ?1",
        params![run_id, path],
    )?;
    Ok(())
}

/// Deletes a run and its results on the raw connection, in one transaction. The caller holds the
/// deletion barrier of the kind (`local_data::clear::clear_rows`), so nothing writes meanwhile.
#[allow(clippy::disallowed_methods)]
pub fn delete_run_rows(conn: &Connection, run_id: &str) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM selftest_results_no_sync WHERE run_id = ?1",
        params![run_id],
    )?;
    tx.execute(
        "DELETE FROM selftest_runs_no_sync WHERE run_id = ?1",
        params![run_id],
    )?;
    tx.commit()
}

/// Marks every run still `running` as `interrupted`; returns how many there were. A run is still
/// `running` at a start only when the app ended while it went.
pub fn interrupt_running(tx: &mut CrdtTransaction<'_>, now_ms: i64) -> haex_crdt::Result<usize> {
    writers_allowed()?;
    tx.execute(
        "UPDATE selftest_runs_no_sync SET state = 'interrupted', ended_at_ms = ?1 \
         WHERE state = 'running'",
        params![now_ms],
    )
}

/// Writes one result of a run as it arrives.
pub fn insert_result(
    tx: &mut CrdtTransaction<'_>,
    run_id: &str,
    row: &ResultRow,
) -> haex_crdt::Result<()> {
    writers_allowed()?;
    tx.execute(
        &format!(
            "INSERT INTO selftest_results_no_sync (run_id, {RESULT_COLUMNS}) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
        ),
        params![
            run_id,
            row.seq,
            row.suite,
            row.check_id,
            row.name,
            row.outcome,
            row.duration_ms,
            row.detail,
            row.tried,
            row.value,
            row.unit,
            row.target,
            row.judged,
            row.source,
        ],
    )?;
    Ok(())
}

/// Deletes a run and its results. The results go first on purpose: the delete does not rely on the
/// connection having foreign keys on.
pub fn delete_run(tx: &mut CrdtTransaction<'_>, run_id: &str) -> haex_crdt::Result<()> {
    writers_allowed()?;
    tx.execute(
        "DELETE FROM selftest_results_no_sync WHERE run_id = ?1",
        params![run_id],
    )?;
    tx.execute(
        "DELETE FROM selftest_runs_no_sync WHERE run_id = ?1",
        params![run_id],
    )?;
    Ok(())
}

/// A run, `None` when there is none with this id.
pub fn read_run(q: &mut impl Query, run_id: &str) -> haex_crdt::Result<Option<RunRow>> {
    q.query_row(
        &format!("SELECT {RUN_COLUMNS} FROM selftest_runs_no_sync WHERE run_id = ?1"),
        params![run_id],
        |r| {
            Ok(RunRow {
                run_id: r.get(0)?,
                started_at_ms: r.get(1)?,
                ended_at_ms: r.get(2)?,
                state: r.get(3)?,
                vault_kind: r.get(4)?,
                summary_json: r.get(5)?,
                environment_json: r.get(6)?,
                report_file: r.get(7)?,
            })
        },
    )
}

/// The results of a run in the order they arrived.
pub fn read_results(q: &mut impl Query, run_id: &str) -> haex_crdt::Result<Vec<ResultRow>> {
    q.query_map(
        &format!(
            "SELECT {RESULT_COLUMNS} FROM selftest_results_no_sync WHERE run_id = ?1 ORDER BY seq"
        ),
        params![run_id],
        |r| {
            Ok(ResultRow {
                seq: r.get(0)?,
                suite: r.get(1)?,
                check_id: r.get(2)?,
                name: r.get(3)?,
                outcome: r.get(4)?,
                duration_ms: r.get(5)?,
                detail: r.get(6)?,
                tried: r.get(7)?,
                value: r.get(8)?,
                unit: r.get(9)?,
                target: r.get(10)?,
                judged: r.get::<_, i64>(11)? != 0,
                source: r.get(12)?,
            })
        },
    )
}

/// Every run, newest first, with the bytes of its text columns and of its results (an estimate of
/// the space, not the pages the file holds).
pub fn list_runs(q: &mut impl Query) -> haex_crdt::Result<Vec<RunSummary>> {
    q.query_map(
        "SELECT r.run_id, r.started_at_ms, r.state, r.vault_kind, \
           COALESCE(LENGTH(r.summary_json), 0) + COALESCE(LENGTH(r.environment_json), 0) \
           + COALESCE((SELECT SUM(LENGTH(s.suite) + LENGTH(s.check_id) + LENGTH(s.name) \
               + LENGTH(s.outcome) + COALESCE(LENGTH(s.detail), 0) + COALESCE(LENGTH(s.tried), 0) \
               + COALESCE(LENGTH(s.unit), 0) + LENGTH(s.source) + 32) \
             FROM selftest_results_no_sync s WHERE s.run_id = r.run_id), 0) \
         FROM selftest_runs_no_sync r ORDER BY r.started_at_ms DESC, r.run_id DESC",
        params![],
        |r| {
            Ok(RunSummary {
                run_id: r.get(0)?,
                started_at_ms: r.get(1)?,
                state: r.get(2)?,
                vault_kind: r.get(3)?,
                bytes: r.get(4)?,
            })
        },
    )
}
