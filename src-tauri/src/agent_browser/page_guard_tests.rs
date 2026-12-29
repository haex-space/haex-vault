//! Tests, against a fake browser, for what keeps a page from hanging or slipping past the checks:
//! the service worker bypass of each tab, the dismissal of dialogs (spec 065 FR-030) and the
//! request interception of shared and service workers (FR-047).

use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::cdp::mod_tests::{connected, FakeBrowser};
use super::marker::MarkerTexts;
use super::sites::Verdict;
use super::tab::{Guard, Tab, TabHooks};
use super::worker_watch;

/// A reply that satisfies every command of a tab's set-up.
fn answer(browser: &mut FakeBrowser, command: &Value) {
    browser.send(json!({
        "id": command["id"],
        "result": {
            "targetId": "T",
            "sessionId": "S",
            "identifier": "1",
            "executionContextId": 1,
            "frameTree": { "frame": { "id": "T", "loaderId": "L", "url": "about:blank" } },
            "result": { "value": true }
        }
    }));
}

/// Answers every command and hands it to the test; sends `event` after the command `after`.
fn serve(mut browser: FakeBrowser, after: &'static str, event: Value) -> mpsc::Receiver<Value> {
    let (seen, commands) = mpsc::channel();
    std::thread::spawn(move || {
        while let Some(command) = browser.try_command() {
            answer(&mut browser, &command);
            if command["method"] == after {
                browser.send(event.clone());
            }
            if seen.send(command).is_err() {
                return;
            }
        }
    });
    commands
}

/// The commands up to and including `method`.
fn until(commands: &mpsc::Receiver<Value>, method: &str) -> Vec<Value> {
    let mut seen = Vec::new();
    loop {
        let command = commands
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("no {method} after {seen:?}"));
        let found = command["method"] == method;
        seen.push(command);
        if found {
            return seen;
        }
    }
}

fn refuse_all() -> Guard {
    Arc::new(|_| Box::pin(async { Verdict::Refuse("site_blocked") }))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tab_bypasses_service_workers_and_dismisses_dialogs() {
    let (connection, browser) = connected();
    let commands = serve(
        browser,
        "Page.setInterceptFileChooserDialog",
        json!({
            "method": "Page.javascriptDialogOpening",
            "sessionId": "S",
            "params": { "type": "confirm", "message": "Really?" }
        }),
    );
    let (heard, dialogs) = mpsc::channel();
    let hooks = TabHooks {
        texts: MarkerTexts::new("en", false, "Agent"),
        paused: Arc::new(|| false),
        on_signal: Arc::new(|_| {}),
        on_target: Arc::new(|_| {}),
        filter: None,
        on_blocked: Arc::new(|_| {}),
        on_document_blocked: None,
        on_dialog: Arc::new(move |params: &Value| {
            let _ = heard.send(params["message"].clone());
        }),
        consent: false,
    };
    let connection = Arc::new(connection);
    let tab = Tab::open(&connection, "t1".to_owned(), refuse_all(), hooks)
        .await
        .expect("the tab");

    let seen = until(&commands, "Page.handleJavaScriptDialog");
    let bypass = seen
        .iter()
        .find(|command| command["method"] == "Network.setBypassServiceWorker")
        .expect("the bypass");
    assert_eq!(bypass["sessionId"], "S");
    assert_eq!(bypass["params"], json!({ "bypass": true }));
    assert!(seen.iter().any(|c| c["method"] == "Network.enable"));
    assert_eq!(
        seen.last().expect("the dismissal")["params"],
        json!({ "accept": false })
    );
    assert_eq!(
        dialogs.recv_timeout(Duration::from_secs(5)),
        Ok(json!("Really?"))
    );
    drop(tab);
}

fn worker(kind: &str) -> Value {
    json!({
        "sessionId": "W",
        "waitingForDebugger": true,
        "targetInfo": { "targetId": "worker-1", "type": kind }
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_workers_requests_are_held_and_refused_by_the_guard() {
    for kind in ["service_worker", "shared_worker"] {
        let (connection, browser) = connected();
        let commands = serve(
            browser,
            "Runtime.runIfWaitingForDebugger",
            json!({
                "method": "Fetch.requestPaused",
                "sessionId": "W",
                "params": {
                    "requestId": "r1",
                    "resourceType": "Fetch",
                    "request": { "url": "https://bank.example/", "method": "GET" }
                }
            }),
        );
        let connection = Arc::new(connection);
        assert!(worker_watch::take(&connection, &worker(kind), refuse_all()));
        let seen = until(&commands, "Fetch.failRequest");
        let methods: Vec<_> = seen.iter().filter_map(|c| c["method"].as_str()).collect();
        assert_eq!(
            methods,
            [
                "Fetch.enable",
                "Runtime.runIfWaitingForDebugger",
                "Fetch.failRequest"
            ],
            "{kind}: held before it runs"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_worker_that_cannot_be_held_is_closed_and_a_page_is_left_alone() {
    let (connection, mut browser) = connected();
    let connection = Arc::new(connection);
    assert!(!worker_watch::take(
        &connection,
        &worker("page"),
        refuse_all()
    ));
    assert!(worker_watch::take(
        &connection,
        &worker("shared_worker"),
        refuse_all()
    ));
    let script = std::thread::spawn(move || {
        let enable = browser.command();
        browser.send(json!({
            "id": enable["id"],
            "error": { "code": -32601, "message": "'Fetch.enable' wasn't found" }
        }));
        browser.command()
    });
    let close = tokio::task::spawn_blocking(move || script.join())
        .await
        .expect("joined")
        .expect("the script");
    assert_eq!(close["method"], "Target.closeTarget");
    assert_eq!(close["params"]["targetId"], "worker-1");
}
