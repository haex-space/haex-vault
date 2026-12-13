//! Tests of the run host over a real vault (spec 111 T020): what a run stores and what the page is
//! told, in order.

use std::sync::{Arc, Mutex};

use uuid::Uuid;

use super::declaration;
use super::guard::RunGuard;
use super::host::{HostEvent, VaultHost};
use super::runner::{start, RunPlan};
use super::runner_tests::{check, suite};
use super::store::{list_runs, read_results, read_run};
use super::suite::{CheckFuture, Outcome, Progress};
use super::test_support::turn_async;
use crate::extensions::dev;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::{VaultDb, VaultGate};

fn passes(_: Progress) -> CheckFuture {
    Box::pin(async { Outcome::Passed })
}

fn vault() -> (tempfile::TempDir, VaultDb, Uuid) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    (dir, vault, device)
}

fn host(vault: &VaultDb, device: Uuid) -> (VaultHost, Arc<Mutex<Vec<HostEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let emit = Arc::new(move |event| sink.lock().unwrap().push(event));
    (VaultHost::new(vault.clone(), device, emit), events)
}

fn plan<'a>(suites: &'a [super::suite::Suite]) -> RunPlan<'a> {
    RunPlan {
        run_id: "run-1".to_owned(),
        vault_kind: "custom".to_owned(),
        suites,
        reference_device: false,
    }
}

#[tokio::test]
async fn a_run_in_a_declared_vault_is_stored_and_told_in_order() {
    let _turn = turn_async().await;
    let (_dir, vault, device) = vault();
    vault
        .write_blocking(move |tx| {
            dev::set_mode(tx, device, true).map_err(haex_crdt::Error::from)?;
            declaration::declare(tx, false, 1)
        })
        .expect("declare");
    let (host, events) = host(&vault, device);
    let suites = [suite(
        "platform",
        vec![
            check("platform.a", &[], passes),
            check("platform.b", &["platform.a"], passes),
        ],
    )];

    let result = start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    assert_eq!(result.state, "done");
    let (run, results) = vault
        .read_blocking(|q| Ok((read_run(q, "run-1")?, read_results(q, "run-1")?)))
        .expect("read");
    let run = run.expect("the run is stored");
    assert_eq!(
        (run.state.as_str(), run.vault_kind.as_str()),
        ("done", "custom")
    );
    assert!(run.ended_at_ms.is_some());
    assert!(run.summary_json.unwrap().contains("\"passed\":2"));
    assert_eq!(results.len(), 2);

    let told: Vec<String> = events
        .lock()
        .unwrap()
        .iter()
        .map(|event| match event {
            HostEvent::State { state, .. } => format!("state {state}"),
            HostEvent::Progress { row, .. } => format!("result {}", row.check_id),
        })
        .collect();
    assert_eq!(
        told,
        [
            "state running",
            "result platform.a",
            "result platform.b",
            "state done"
        ]
    );
}

#[tokio::test]
async fn a_refused_start_writes_no_row_and_tells_nobody() {
    let _turn = turn_async().await;
    let (_dir, vault, device) = vault();
    // Developer mode on, but the vault was never declared.
    vault
        .write_blocking(move |tx| dev::set_mode(tx, device, true).map_err(Into::into))
        .expect("developer mode");
    let (host, events) = host(&vault, device);
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    let refused = start(&host, &RunGuard::new(), plan(&suites)).await;

    assert!(refused.is_err());
    assert!(vault.read_blocking(|q| list_runs(q)).unwrap().is_empty());
    assert!(events.lock().unwrap().is_empty());
}
