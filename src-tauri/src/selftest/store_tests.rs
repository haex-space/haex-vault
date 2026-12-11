//! Tests of the runs and results store (spec 111 T009).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::store::*;
use crate::local_data::{barrier, KindId};
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::{VaultDb, VaultGate};

/// The write barrier is process-wide, so the tests that write take turns: the one that holds the
/// barrier must not refuse the others.
static TURN: Mutex<()> = Mutex::new(());

fn vault() -> (tempfile::TempDir, VaultDb, MutexGuard<'static, ()>) {
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    (dir, vault, turn)
}

fn new_run(id: &str, at: i64) -> NewRun {
    NewRun {
        run_id: id.to_owned(),
        started_at_ms: at,
        vault_kind: "custom".to_owned(),
    }
}

fn result(seq: i64, outcome: &str) -> ResultRow {
    ResultRow {
        seq,
        suite: "platform".to_owned(),
        check_id: format!("platform.c{seq}"),
        name: format!("Check {seq}"),
        outcome: outcome.to_owned(),
        duration_ms: 7,
        detail: Some("seen".to_owned()),
        tried: None,
        value: None,
        unit: None,
        target: None,
        judged: false,
        source: "app".to_owned(),
    }
}

fn put_run(vault: &VaultDb, id: &str, at: i64, results: i64) {
    let run = new_run(id, at);
    let run_id = id.to_owned();
    vault
        .write_blocking(move |tx| {
            insert_run(tx, &run)?;
            for seq in 1..=results {
                insert_result(tx, &run_id, &result(seq, "passed"))?;
            }
            Ok(())
        })
        .expect("write run");
}

#[test]
fn a_run_and_its_results_are_stored_and_read_back_in_order() {
    let (_dir, vault, _turn) = vault();
    let run = new_run("r1", 100);
    vault
        .write_blocking(|tx| {
            insert_run(tx, &run)?;
            // Results arrive one by one, as the run goes.
            insert_result(tx, "r1", &result(2, "failed"))?;
            insert_result(tx, "r1", &result(1, "passed"))
        })
        .expect("write");

    let (row, results) = vault
        .read_blocking(|q| Ok((read_run(q, "r1")?, read_results(q, "r1")?)))
        .expect("read");
    let row = row.expect("the run exists");
    assert_eq!((row.state.as_str(), row.ended_at_ms), ("running", None));
    assert_eq!(row.vault_kind, "custom");
    let order: Vec<(i64, &str)> = results
        .iter()
        .map(|r| (r.seq, r.outcome.as_str()))
        .collect();
    assert_eq!(order, [(1, "passed"), (2, "failed")]);

    let end = RunEnd {
        ended_at_ms: 200,
        state: "done".to_owned(),
        summary_json: Some("{\"passed\":1}".to_owned()),
        environment_json: None,
    };
    vault
        .write_blocking(|tx| finish_run(tx, "r1", &end))
        .expect("finish");
    let row = vault
        .read_blocking(|q| read_run(q, "r1"))
        .expect("read")
        .expect("exists");
    assert_eq!(row.state, "done");
    assert_eq!(row.ended_at_ms, Some(200));
    assert_eq!(row.summary_json.as_deref(), Some("{\"passed\":1}"));
}

#[test]
fn a_measurement_keeps_its_value_unit_and_target() {
    let (_dir, vault, _turn) = vault();
    let mut measured = result(1, "measurement");
    measured.value = Some(12.5);
    measured.unit = Some("ms".to_owned());
    measured.target = Some(20.0);
    measured.judged = true;
    let expected = measured.clone();
    vault
        .write_blocking(move |tx| {
            insert_run(tx, &new_run("r1", 1))?;
            insert_result(tx, "r1", &measured)
        })
        .expect("write");
    let read = vault
        .read_blocking(|q| read_results(q, "r1"))
        .expect("read");
    assert_eq!(read, [expected]);
}

#[test]
fn runs_are_listed_newest_first_with_the_space_each_takes() {
    let (_dir, vault, _turn) = vault();
    put_run(&vault, "old", 100, 1);
    put_run(&vault, "new", 200, 30);

    let runs = vault.read_blocking(|q| list_runs(q)).expect("list");
    let ids: Vec<&str> = runs.iter().map(|r| r.run_id.as_str()).collect();
    assert_eq!(ids, ["new", "old"]);
    assert!(runs[0].bytes > runs[1].bytes, "{runs:?}");
    assert!(runs[1].bytes > 0);
}

#[test]
fn deleting_a_run_deletes_its_results_and_leaves_the_others() {
    let (_dir, vault, _turn) = vault();
    put_run(&vault, "gone", 100, 3);
    put_run(&vault, "kept", 200, 2);

    vault
        .write_blocking(|tx| delete_run(tx, "gone"))
        .expect("delete");

    let (gone, gone_results, kept_results) = vault
        .read_blocking(|q| {
            Ok((
                read_run(q, "gone")?,
                read_results(q, "gone")?,
                read_results(q, "kept")?,
            ))
        })
        .expect("read");
    assert!(gone.is_none());
    assert!(gone_results.is_empty());
    assert_eq!(kept_results.len(), 2);
}

#[test]
fn every_write_is_refused_while_the_kind_is_being_deleted() {
    let (_dir, vault, _turn) = vault();
    put_run(&vault, "r1", 100, 1);

    let holding = barrier::begin(&KindId::new("self-test")).expect("the barrier");
    let refused = vault.write_blocking(|tx| insert_run(tx, &new_run("r2", 1)));
    assert!(refused.is_err(), "insert_run");
    let refused = vault.write_blocking(|tx| insert_result(tx, "r1", &result(9, "passed")));
    assert!(refused.is_err(), "insert_result");
    let end = RunEnd {
        ended_at_ms: 1,
        state: "done".to_owned(),
        summary_json: None,
        environment_json: None,
    };
    assert!(vault
        .write_blocking(|tx| finish_run(tx, "r1", &end))
        .is_err());
    assert!(vault.write_blocking(|tx| delete_run(tx, "r1")).is_err());
    drop(holding);

    let runs = vault.read_blocking(|q| list_runs(q)).expect("list");
    assert_eq!(runs.len(), 1, "nothing was written while it was held");
    vault
        .write_blocking(|tx| insert_run(tx, &new_run("r2", 1)))
        .expect("allowed again");
}
