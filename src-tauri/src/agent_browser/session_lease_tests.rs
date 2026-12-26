//! How long a session keeps the browser running (spec 065, FR-003); beside [`super`] for its
//! fixtures.

use super::*;

/// FR-003: the browser is not idle while a session lasts, whether a call runs or not.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_holds_the_browser_until_it_ends() {
    if !crate::platform::capabilities().agent_browser {
        return;
    }
    let (sessions, _) = registry();
    let browser = AgentBrowser::default();
    let tools = Arc::new(BrowserTools::new(
        Arc::new(Env),
        browser.clone(),
        new_browser_prompts(),
        Arc::new(|_| {}),
        sessions.clone(),
    ));
    let running = tokio::spawn(async move {
        let call = NativeCall {
            caller: agent(),
            mode: PermissionMode::Auto,
        };
        tools
            .run(
                "browser.tabs.list",
                json!({}),
                &call,
                &CancellationToken::new(),
            )
            .await
    });
    eventually("the session", || !sessions.list().is_empty()).await;
    running.abort();
    let _ = running.await;
    let held = || browser.shared.leases.load(Ordering::SeqCst);
    assert_eq!(held(), 1, "no call runs, the session still holds it");

    sessions.end(&agent()).await;
    assert_eq!(held(), 0);
}
