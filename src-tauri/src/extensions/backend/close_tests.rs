//! The end of the vault session (spec 110, FR-027, SC-010, research R14): closing the vault
//! cancels a backend call that is blocked in a host call, takes its question down, and lets no
//! new call start.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;

use super::error::InvocationError;
use super::limits::RunBounds;
use super::test_support::setup;
use super::{cancel_on_close, fixtures, run_call};

#[test]
fn closing_the_vault_cancels_a_call_blocked_in_a_dialog_and_refuses_the_next() {
    let component = fixtures::calls_host("extension_dialog_confirm", r#"{"message":"Sure?"}"#);
    let s = setup(&component);
    let watcher = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    // The same hook the app starts: the gate's token cancels every backend call.
    let hook = {
        let (token, host) = (s.gate.token(), Arc::clone(&s.ctx.host));
        thread::spawn(move || watcher.block_on(cancel_on_close(token, host)))
    };

    let running = {
        let ctx = s.ctx.clone();
        thread::spawn(move || run_call(&ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT))
    };
    let until = Instant::now() + Duration::from_secs(5);
    while !s
        .recorded
        .0
        .lock()
        .expect("lock")
        .iter()
        .any(|(event, _)| event == "extension-dialog-request")
    {
        assert!(Instant::now() < until, "the dialog never opened");
        thread::sleep(Duration::from_millis(5));
    }

    let closed_at = Instant::now();
    assert!(s.gate.request_close());
    let outcome = running.join().expect("the invocation");
    assert_eq!(outcome, Err(InvocationError::Cancelled));
    assert!(
        closed_at.elapsed() < Duration::from_secs(2),
        "ended at the close, not at its own bound: {:?}",
        closed_at.elapsed()
    );
    hook.join().expect("the hook ends after the cancel");

    // The abandoned worker takes the question down right after the cancel.
    let until = Instant::now() + Duration::from_secs(2);
    while !s
        .recorded
        .0
        .lock()
        .expect("lock")
        .iter()
        .any(|(event, _)| event == "extension-dialog-ended")
    {
        assert!(Instant::now() < until, "the question was not taken down");
        thread::sleep(Duration::from_millis(5));
    }

    // No call starts in the window between the close and the end of the process.
    assert_eq!(
        run_call(&s.ctx, &json!({"operation": "go"}), &RunBounds::DEFAULT),
        Err(InvocationError::Cancelled)
    );
}
