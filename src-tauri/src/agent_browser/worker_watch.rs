//! Shared and service workers of the agent browser. No page session sees their requests, so each
//! one gets the request interception of its own before it runs, with a guard that cannot ask: it
//! refuses what a live agent session may not send without a question
//! ([`super::sessions::BrowserSessions::worker_guard`]). A worker that cannot be held is closed.

use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::cdp::{fetch, runtime, target, Connection};
use super::filter_watch::until_detached;
use super::tab::Guard;
use super::tab_watch::{watch, Reports};

/// Takes the new target of `attached` (a `Target.attachedToTarget` of the browser, waiting for
/// haex-vault) when it is a shared or service worker; `false` leaves it.
pub(super) fn take(connection: &Arc<Connection>, attached: &Value, guard: Guard) -> bool {
    let info = &attached["targetInfo"];
    if !matches!(
        info["type"].as_str(),
        Some("service_worker" | "shared_worker")
    ) {
        return false;
    }
    let (Some(worker), Some(session)) = (info["targetId"].as_str(), attached["sessionId"].as_str())
    else {
        return false;
    };
    let events = connection.subscribe(Some(session));
    let detached = connection.subscribe(None);
    let (connection, worker, session) = (
        Arc::clone(connection),
        worker.to_owned(),
        session.to_owned(),
    );
    tokio::spawn(async move {
        if let Err(error) = fetch::hold_requests(&connection, &session, false).await {
            log::warn!("agent browser: closing a worker whose requests cannot be held: {error}");
            if let Err(error) = target::close(&connection, &worker).await {
                log::warn!("agent browser: closing that worker: {error}");
            }
            return;
        }
        let reports = Reports {
            texts: None,
            paused: Arc::new(|| false),
            on_signal: Arc::new(|_| {}),
            on_target: Arc::new(|_| {}),
            filter: None,
            initial_pages: Default::default(),
            on_blocked: Arc::new(|_| {}),
            on_document_blocked: None,
            on_dialog: None,
            consent: false,
            frame_sessions: Default::default(),
            skip: None,
        };
        let watching = watch(
            Arc::clone(&connection),
            session.clone(),
            None,
            events,
            guard,
            Arc::new(Mutex::new(None)),
            reports,
        );
        if let Err(error) = runtime::run_if_waiting(&connection, &session).await {
            log::debug!("agent browser: a worker did not go on: {error}");
        }
        tokio::select! {
            () = watching => {}
            () = until_detached(detached, session) => {}
        }
    });
    true
}
