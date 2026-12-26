//! Tests of the run host over a real vault (spec 111 T020): what a run stores and what the page is
//! told, in order.

use std::sync::{Arc, Mutex};

use uuid::Uuid;

use super::declaration;
use super::guard::RunGuard;
use super::host::{HostEvent, VaultHost};
use super::report::Environment;
use super::run_log::LogLevelControl;
use super::runner::{start, RunPlan};
use super::runner_tests::{check, suite};
use super::store::{list_runs, read_results, read_run};
use super::suite::{CheckFuture, Outcome, Progress};
use super::test_support::{turn_async, FakeLevel};
use crate::diagnostic_log::level::LogLevel;
use crate::extensions::dev;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::{VaultDb, VaultGate};

fn passes(_: Progress) -> CheckFuture {
    Box::pin(async { Outcome::Passed })
}

pub(super) fn vault() -> (tempfile::TempDir, VaultDb, Uuid) {
    let (dir, db) = open_test_vault();
    let vault = VaultGate::new().vault_db(Arc::new(db)).unwrap();
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .unwrap()[0]
        .vault_device_uuid;
    (dir, vault, device)
}

pub(super) fn environment() -> Environment {
    Environment {
        os: "linux".to_owned(),
        os_version: "6".to_owned(),
        arch: "x86_64".to_owned(),
        web_view: "WebKitGTK".to_owned(),
        web_view_version: "2".to_owned(),
        app_version: "3".to_owned(),
        device_model: None,
        memory_bytes: 1,
        free_bytes: 2,
        reference_device: false,
    }
}

fn host_at(
    vault: &VaultDb,
    device: Uuid,
    level: &Arc<FakeLevel>,
) -> (VaultHost, Arc<Mutex<Vec<HostEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let emit = Arc::new(move |event| sink.lock().unwrap().push(event));
    let level: Arc<dyn LogLevelControl> = level.clone();
    (
        VaultHost::new(
            vault.clone(),
            device,
            false,
            true,
            emit,
            level,
            environment(),
        ),
        events,
    )
}

pub(super) fn host(vault: &VaultDb, device: Uuid) -> (VaultHost, Arc<Mutex<Vec<HostEvent>>>) {
    host_at(vault, device, &FakeLevel::at(LogLevel::Standard))
}

pub(super) fn declared(vault: &VaultDb, device: Uuid) {
    vault
        .write_blocking(move |tx| {
            dev::set_mode(tx, device, true).map_err(haex_crdt::Error::from)?;
            declaration::declare(tx, false, 1)
        })
        .expect("declare");
}

pub(super) fn plan<'a>(suites: &'a [super::suite::Suite]) -> RunPlan<'a> {
    RunPlan {
        run_id: "run-1".to_owned(),
        vault_kind: "custom".to_owned(),
        suites,
        reference_device: false,
        extensions: &[],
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

#[tokio::test]
async fn a_run_raises_the_log_to_verbose_and_restores_it_and_keeps_the_environment() {
    let _turn = turn_async().await;
    let (_dir, vault, device) = vault();
    declared(&vault, device);
    let level = FakeLevel::at(LogLevel::Standard);
    let (host, _) = host_at(&vault, device, &level);
    // While the check runs the state row names the run and the level to go back to.
    let watched = vault.clone();
    let seen = Arc::new(Mutex::new(None));
    let to_seen = Arc::clone(&seen);
    let during = move |_: Progress| -> CheckFuture {
        let (vault, to_seen) = (watched.clone(), Arc::clone(&to_seen));
        Box::pin(async move {
            *to_seen.lock().unwrap() =
                Some(vault.read_blocking(|q| declaration::read_state(q)).unwrap());
            Outcome::Passed
        })
    };
    let mut watcher = check("platform.a", &[], passes);
    watcher.run = Box::new(during);
    let suites = [suite("platform", vec![watcher])];

    start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    let during = seen.lock().unwrap().clone().expect("the check ran");
    assert_eq!(during.active_run.as_deref(), Some("run-1"));
    assert_eq!(during.level_before.as_deref(), Some("standard"));
    assert_eq!(
        *level.sets.lock().unwrap(),
        [LogLevel::Verbose, LogLevel::Standard]
    );
    let (after, run) = vault
        .read_blocking(|q| Ok((declaration::read_state(q)?, read_run(q, "run-1")?)))
        .expect("read");
    assert_eq!((after.active_run, after.level_before), (None, None));
    let stored: Environment =
        serde_json::from_str(&run.unwrap().environment_json.expect("environment")).expect("json");
    assert_eq!(stored, environment());
}

#[tokio::test]
async fn a_log_that_was_verbose_already_is_left_as_it_was() {
    let _turn = turn_async().await;
    let (_dir, vault, device) = vault();
    declared(&vault, device);
    let level = FakeLevel::at(LogLevel::Verbose);
    let (host, _) = host_at(&vault, device, &level);
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");

    assert!(level.sets.lock().unwrap().is_empty());
    assert_eq!(level.current(), LogLevel::Verbose);
}

#[tokio::test]
async fn the_page_hears_of_the_end_once_a_new_run_can_start() {
    let _turn = turn_async().await;
    let (_dir, vault, device) = vault();
    declared(&vault, device);
    let guard = Arc::new(RunGuard::new());
    let active_at_end = Arc::new(Mutex::new(None));
    let (asked, seen) = (Arc::clone(&guard), Arc::clone(&active_at_end));
    let emit = Arc::new(move |event| {
        if matches!(&event, HostEvent::State { state, .. } if state == "done") {
            *seen.lock().unwrap() = Some(asked.active());
        }
    });
    let host = VaultHost::new(
        vault.clone(),
        device,
        false,
        true,
        emit,
        FakeLevel::at(LogLevel::Standard),
        environment(),
    );
    let suites = [suite("platform", vec![check("platform.a", &[], passes)])];

    start(&host, &guard, plan(&suites)).await.expect("run");

    assert_eq!(*active_at_end.lock().unwrap(), Some(None));
}
