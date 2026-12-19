//! A run holds nothing of the vault and sends nothing (spec 111 T043, SC-011, FR-020): the whole
//! engine runs in a vault seeded with known secrets, and neither the report nor the log holds any
//! of them; a fake endpoint the vault names counts zero requests.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use haex_crdt::rusqlite::params;

use super::guard::RunGuard;
use super::host_tests::{declared, environment, host, plan, vault};
use super::run_ops::read_report;
use super::runner::start;
use super::suites::{self, Env};
use super::{report, store};
use crate::test_log;

const SECRET_NAME: &str = "secret-provider-name-6c1f2e";
const SECRET_KEY: &str = "secret-api-key-b7d90a41";
const SECRET_TITLE: &str = "secret-thread-title-3e58d2";

/// A listener that counts the connections made to it until `stop` is set.
fn counting_endpoint() -> (String, Arc<AtomicUsize>, Arc<AtomicBool>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    let (hits, stop) = (
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicBool::new(false)),
    );
    let (counted, stopped) = (Arc::clone(&hits), Arc::clone(&stop));
    std::thread::spawn(move || {
        while !stopped.load(Ordering::SeqCst) {
            if listener.accept().is_ok() {
                counted.fetch_add(1, Ordering::SeqCst);
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    });
    (url, hits, stop)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_leaves_the_secrets_of_the_vault_out_of_the_report_and_the_log_and_sends_nothing() {
    test_log::install();
    let _turn = super::test_support::turn_async().await;
    let (_dir, vault, device) = vault();
    let (endpoint, hits, stop) = counting_endpoint();
    let url = endpoint.clone();
    vault
        .write(move |tx| {
            tx.execute(
                "INSERT INTO providers (id, kind, name, base_url, credentials, created_at) \
                 VALUES ('p-secret', 'api_key', ?1, ?2, ?3, 1)",
                params![SECRET_NAME, url, SECRET_KEY.as_bytes()],
            )?;
            tx.execute(
                "INSERT INTO chat_threads (id, title, created_at, updated_at) VALUES ('t-secret', ?1, 1, 1)",
                params![SECRET_TITLE],
            )
            .map(drop)
        })
        .await
        .expect("seed");
    declared(&vault, device);

    let scratch = tempfile::tempdir().expect("scratch");
    let env = Env {
        scratch: scratch.path().to_path_buf(),
        big_file_bytes: 1024 * 1024,
        free_bytes: Arc::new(|_| Some(64 * 1024 * 1024 * 1024)),
        ..Env::default()
    };
    let suites = suites::all(&env);
    let (host, _events) = host(&vault, device);

    start(&host, &RunGuard::new(), plan(&suites))
        .await
        .expect("run");
    stop.store(true, Ordering::SeqCst);

    let logs = tempfile::tempdir().expect("log folder");
    let run = read_report(&vault, logs.path(), "run-1", &environment())
        .await
        .expect("report");
    let rows = vault
        .read(|q| store::read_results(q, "run-1"))
        .await
        .expect("rows");
    let seen = format!(
        "{}\n{}",
        report::to_json(&run).expect("json"),
        report::to_text(&run)
    );
    for secret in [SECRET_NAME, SECRET_KEY, SECRET_TITLE, endpoint.as_str()] {
        assert!(!seen.contains(secret), "the report holds {secret}");
        assert!(!test_log::all().contains(secret), "the log holds {secret}");
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0, "the run made a request");
    assert!(
        rows.iter()
            .all(|row| row.check_id != "sync-proof.nothing-synced"),
        "the engine wrote to a table that syncs"
    );
}
