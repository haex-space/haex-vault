//! The tracker filters for every page of the agent browser, also for the pages no agent session
//! holds: a tab the user opens, a tab an agent worked in after its session ended, and the tab the
//! browser starts with (spec 065 FR-045, amended 2026-12-03, research R16).
//!
//! A session's tabs are filtered by their own [`super::tab::Tab`], which also holds the requests for
//! the rights of the agent. This watch gives each page of the browser a session of its own for the
//! filters alone, kept for as long as the page lives. While a session holds the page, the watch lets
//! every request go on at once and the tab's filter decides, so a block still ends the agent's tool
//! as before; once no session holds it, the watch decides alone.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc::UnboundedReceiver;

use futures::future::BoxFuture;
use serde_json::Value;

use super::cdp::{fetch, page, runtime, target, Connection, Event};
use super::error::Result;
use super::filters::LiveFilter;
use super::sites::Verdict;
use super::tab::Guard;
use super::tab_watch::{watch, Reports};

/// Whether a session of an agent holds the page target `target`.
pub type Owned = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// The filters a page gets now; `None` while blocking is off. The first call after a start may wait
/// for the first download of the lists.
pub type FilterSource = Arc<dyn Fn() -> BoxFuture<'static, Option<LiveFilter>> + Send + Sync>;

/// What the watch needs from the app.
#[derive(Clone)]
pub struct FilterWatch {
    pub filter: FilterSource,
    pub owned: Owned,
}

/// The page target an attached target announces: its id; `None` for anything else (a worker, a
/// frame in its own process).
pub(super) fn page_target(attached: &Value) -> Option<&str> {
    let info = &attached["targetInfo"];
    if info["type"] != "page" {
        return None;
    }
    info["targetId"].as_str()
}

impl FilterWatch {
    /// Gives the page `target` its filter session. When this returns, the requests of the page are
    /// held for the filters; with blocking off nothing is set up.
    pub async fn cover(&self, connection: &Arc<Connection>, target: &str) -> Result<()> {
        let Some(filter) = (self.filter)().await else {
            return Ok(());
        };
        let session = target::attach(connection, target).await?;
        let events = connection.subscribe(Some(&session));
        let detached = connection.subscribe(None);
        let owned = Arc::clone(&self.owned);
        let held = target.to_owned();
        let reports = Reports {
            texts: None,
            paused: Arc::new(|| false),
            on_signal: Arc::new(|_| {}),
            on_target: Arc::new(|_| {}),
            filter: Some(filter),
            on_blocked: Arc::new(|_| {}),
            on_document_blocked: None,
            on_dialog: None,
            consent: false,
            frame_sessions: Default::default(),
            skip: Some(Arc::new(move || owned(&held))),
            initial_pages: HashMap::new(),
        };
        let prepared: Result<Value> = async {
            fetch::hold_requests(connection, &session, true).await?;
            target::attach_frames(connection, &session).await?;
            page::enable(connection, &session).await?;
            connection
                .call("Page.getFrameTree", serde_json::json!({}), Some(&session))
                .await
        }
        .await;
        let frame_tree = match prepared {
            Ok(tree) => tree,
            Err(error) => {
                let _ = target::detach(connection, &session).await;
                return Err(error);
            }
        };
        let mut initial_pages = HashMap::new();
        collect_frame_pages(&frame_tree["frameTree"], &mut initial_pages);
        let reports = Reports {
            initial_pages,
            ..reports
        };
        let watching = watch(
            Arc::clone(connection),
            session.clone(),
            Some(target.to_owned()),
            events,
            go_on(),
            Arc::new(Mutex::new(None)),
            reports,
        );
        let own = session.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = watching => {}
                () = until_detached(detached, own) => {}
            }
        });
        Ok(())
    }

    /// Covers the pages the browser already has.
    pub async fn cover_existing(&self, connection: &Arc<Connection>) {
        let targets = match connection
            .call("Target.getTargets", serde_json::json!({}), None)
            .await
        {
            Ok(targets) => targets,
            Err(error) => {
                log::debug!("agent browser: listing the pages for the filters: {error}");
                return;
            }
        };
        let pages = targets["targetInfos"].as_array().into_iter().flatten();
        for id in pages
            .filter(|info| info["type"] == "page")
            .filter_map(|info| info["targetId"].as_str())
        {
            if let Err(error) = self.cover(connection, id).await {
                log::debug!("agent browser: a page without the filters: {error}");
            }
        }
    }

    /// Takes the new page target that waits for haex-vault (`attached`, its `Target.attachedToTarget`),
    /// covers it and lets it go on. `true` when it did; `false` for a target that is no page.
    pub fn take_new_page(self: &Arc<Self>, connection: &Arc<Connection>, attached: &Value) -> bool {
        let Some(page) = page_target(attached) else {
            return false;
        };
        let Some(waiting) = attached["sessionId"].as_str() else {
            return false;
        };
        let (watch, connection) = (Arc::clone(self), Arc::clone(connection));
        let (page, waiting) = (page.to_owned(), waiting.to_owned());
        tokio::spawn(async move {
            if let Err(error) = watch.cover(&connection, &page).await {
                log::debug!("agent browser: a new page without the filters: {error}");
                if let Err(close_error) = target::close(&connection, &page).await {
                    log::debug!(
                        "agent browser: an uncovered new page could not be closed: {close_error}"
                    );
                }
                return;
            }
            if let Err(error) = runtime::run_if_waiting(&connection, &waiting).await {
                log::debug!("agent browser: a new page did not go on: {error}");
            }
        });
        true
    }

    /// Covers the page a session took (it lets the page go on itself).
    pub fn cover_taken_page(self: &Arc<Self>, connection: &Arc<Connection>, attached: &Value) {
        let Some(page) = page_target(attached) else {
            return;
        };
        let (watch, connection, page) = (Arc::clone(self), Arc::clone(connection), page.to_owned());
        tokio::spawn(async move {
            if let Err(error) = watch.cover(&connection, &page).await {
                log::debug!("agent browser: a taken page without the filters: {error}");
            }
        });
    }
}

/// Ends when the target of `session` leaves or the browser ends: what watches it goes with it.
/// `events` are the browser's own.
pub(super) async fn until_detached(mut events: UnboundedReceiver<Event>, session: String) {
    while let Some(event) = events.recv().await {
        if event.method == "Target.detachedFromTarget"
            && event.params["sessionId"] == session.as_str()
        {
            return;
        }
    }
}

/// Adds the current documents in a frame tree, so request rules can use their page address even
/// when the page committed before this filter session attached.
fn collect_frame_pages(tree: &Value, pages: &mut HashMap<String, String>) {
    let frame = &tree["frame"];
    if let (Some(id), Some(url)) = (frame["id"].as_str(), frame["url"].as_str()) {
        pages.insert(id.to_owned(), url.to_owned());
    }
    if let Some(children) = tree["childFrames"].as_array() {
        for child in children {
            collect_frame_pages(child, pages);
        }
    }
}

/// The guard of a page without a session: every request that passes the filters goes on.
fn go_on() -> Guard {
    Arc::new(|_| Box::pin(async { Verdict::Go }))
}
