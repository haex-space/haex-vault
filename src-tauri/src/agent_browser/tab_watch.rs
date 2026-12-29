//! What runs beside each agent tab ([`super::tab`]): it answers the requests the tab holds through
//! its guard, sets up the frames that attach to it with the same checks, and reports what the
//! marker reports and each frame's target to the tab's session.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

use super::cdp::{fetch, network, page, runtime, target, Connection, Event};
use super::filters::{self, LiveFilter, TrackerFilter};
use super::marker::{self, MarkerTexts, Signal};
use super::sites::Verdict;
use super::submit;
use super::tab::{Guard, IsPaused, OnBlocked, OnDialog, OnSignal, OnTarget, Paused, ABANDONED};
use crate::locks::lock_or_recover;

/// What [`watch`] reports.
#[derive(Clone)]
pub(super) struct Reports {
    /// The marker's texts and state, for the marker of each new document; `None` for a page that
    /// shows no marker (the filter watch of [`super::filter_watch`]).
    pub texts: Option<MarkerTexts>,
    pub paused: IsPaused,
    pub on_signal: OnSignal,
    pub on_target: OnTarget,
    /// The tracker filters; a request they block never leaves the browser (research R16).
    pub filter: Option<LiveFilter>,
    /// Documents already committed before this watch started, keyed by frame id.
    pub initial_pages: HashMap<String, String>,
    pub on_blocked: OnBlocked,
    /// Called for a page of the tab's own frame the lists block.
    pub on_document_blocked: Option<OnBlocked>,
    /// Hears of a dialog of the page that was dismissed; `None` for a page that is no agent's,
    /// whose dialogs stay for the user.
    pub on_dialog: Option<OnDialog>,
    /// Whether the consent script runs in the frames too.
    pub consent: bool,
    /// The sessions of the frames of an agent tab that run in their own process.
    pub frame_sessions: FrameSessions,
    /// When it says so, a paused request goes on untouched: another session of the page decides.
    pub skip: Option<Skip>,
}

/// The frame sessions of one tab.
pub(super) type FrameSessions = Arc<Mutex<BTreeSet<String>>>;

/// Whether another session of the page answers its requests.
pub(super) type Skip = Arc<dyn Fn() -> bool + Send + Sync>;

/// Child frame watches must stop when the parent watch ends, including when its future is canceled.
#[derive(Default)]
struct ChildWatches(HashMap<String, tokio::task::JoinHandle<()>>);

impl Drop for ChildWatches {
    fn drop(&mut self) {
        for watch in self.0.values() {
            watch.abort();
        }
    }
}

/// Answers the paused requests of `session` and sets up the frames that attach to it. A refused
/// document of `main` (the tab's own frame, whose id is the target's) and any refused request that
/// would have changed something fail a tool; a refused frame stays empty. What the marker reports
/// goes to `on_signal`, each frame's target to `on_target`. Boxed, since a frame's own frames are
/// watched by the same function.
pub(super) fn watch(
    connection: Arc<Connection>,
    session: String,
    main: Option<String>,
    mut events: UnboundedReceiver<Event>,
    guard: Guard,
    refused: Arc<Mutex<Option<&'static str>>>,
    reports: Reports,
) -> BoxFuture<'static, ()> {
    Box::pin(async move {
        // The address of the document in each frame of this session, the source the tracker
        // filters judge a request by (research R16).
        let mut pages = reports.initial_pages.clone();
        let mut child_watches = ChildWatches::default();
        // Its end, also when this future is dropped, ends the decisions that still wait.
        let watching = CancellationToken::new();
        let _ended = watching.clone().drop_guard();
        while let Some(event) = events.recv().await {
            match event.method.as_str() {
                "Fetch.requestPaused" => {
                    if reports.skip.as_ref().is_some_and(|skip| skip()) {
                        if let Some(request) = event.params["requestId"].as_str() {
                            let (connection, session, request) =
                                (Arc::clone(&connection), session.clone(), request.to_owned());
                            tokio::spawn(async move {
                                let _ = fetch::go_on(&connection, &session, &request).await;
                            });
                        }
                        continue;
                    }
                    let frame = event.params["frameId"].as_str();
                    let is_main = main.is_some() && frame == main.as_deref();
                    let (connection, session, guard) =
                        (Arc::clone(&connection), session.clone(), Arc::clone(&guard));
                    let main = is_main.then(|| Arc::clone(&refused));
                    let any = Arc::clone(&refused);
                    let ended = watching.clone();
                    let blocking =
                        reports
                            .filter
                            .as_ref()
                            .and_then(LiveFilter::get)
                            .map(|filter| {
                                Blocking {
                                    filter,
                                    frame_page: frame.and_then(|frame| pages.get(frame)).cloned(),
                                    on_blocked: Arc::clone(&reports.on_blocked),
                                    on_document_blocked: reports.on_document_blocked.clone(),
                                    // While the user has the browser, nothing fails a tool.
                                    fails_tool: !(reports.paused)(),
                                }
                            });
                    tokio::spawn(async move {
                        let main = main.as_deref();
                        decide(
                            &connection,
                            &session,
                            &event.params,
                            &guard,
                            main,
                            &any,
                            blocking,
                            &ended,
                        )
                        .await;
                    });
                }
                "Page.frameNavigated" => {
                    let frame = &event.params["frame"];
                    if let (Some(id), Some(url)) = (frame["id"].as_str(), frame["url"].as_str()) {
                        pages.insert(id.to_owned(), url.to_owned());
                    }
                }
                "Page.frameDetached" => {
                    if let Some(id) = event.params["frameId"].as_str() {
                        pages.remove(id);
                    }
                }
                "Target.attachedToTarget" => {
                    let Some(child) = event.params["sessionId"].as_str().map(str::to_owned) else {
                        continue;
                    };
                    if let Some(frame) = event.params["targetInfo"]["targetId"].as_str() {
                        (reports.on_target)(frame);
                    }
                    let child_events = connection.subscribe(Some(&child));
                    let child_watch = tokio::spawn(watch(
                        Arc::clone(&connection),
                        child.clone(),
                        None,
                        child_events,
                        Arc::clone(&guard),
                        Arc::clone(&refused),
                        reports.clone(),
                    ));
                    child_watches.0.insert(child.clone(), child_watch);
                    // A frame of an agent tab opens no file chooser while the agent steers.
                    let agents = reports.texts.is_some();
                    if agents {
                        lock_or_recover(&reports.frame_sessions).insert(child.clone());
                    }
                    let paused = Arc::clone(&reports.paused);
                    let connection = Arc::clone(&connection);
                    let texts = reports.texts.clone();
                    let all = reports.filter.is_some();
                    let consent = reports.consent;
                    tokio::spawn(async move {
                        // The frame waits for haex-vault; its documents are held before it may go on.
                        let _ = fetch::hold_requests(&connection, &child, all).await;
                        let _ = target::attach_frames(&connection, &child).await;
                        if agents {
                            let _ = network::bypass_service_workers(&connection, &child).await;
                        }
                        let _ = page::enable(&connection, &child).await;
                        if agents {
                            let _ =
                                page::intercept_file_chooser(&connection, &child, !paused()).await;
                        }
                        if let Some(texts) = &texts {
                            let _ = marker::install(&connection, &child, texts).await;
                        }
                        if consent {
                            let _ = super::consent::install(&connection, &child).await;
                        }
                        let _ = runtime::run_if_waiting(&connection, &child).await;
                    });
                }
                "Target.detachedFromTarget" => {
                    if let Some(child) = event.params["sessionId"].as_str() {
                        lock_or_recover(&reports.frame_sessions).remove(child);
                        if let Some(watch) = child_watches.0.remove(child) {
                            watch.abort();
                        }
                    }
                }
                // An open dialog stops the page's script, and with it every call on the page. While
                // the user has the browser, the dialog is theirs.
                "Page.javascriptDialogOpening" => {
                    let Some(on_dialog) = &reports.on_dialog else {
                        continue;
                    };
                    if (reports.paused)() {
                        continue;
                    }
                    let on_dialog = Arc::clone(on_dialog);
                    let params = event.params.clone();
                    let (connection, session) = (Arc::clone(&connection), session.clone());
                    tokio::spawn(async move {
                        match page::dismiss_dialog(&connection, &session).await {
                            Ok(()) => on_dialog(&params),
                            Err(error) => {
                                log::debug!("agent browser: dismissing a dialog: {error}");
                            }
                        }
                    });
                }
                // The browser kept the chooser shut; the tool that opened it says so.
                "Page.fileChooserOpened" => {
                    *lock_or_recover(&refused) = Some("file_chooser");
                }
                "Runtime.bindingCalled" => match Signal::of(&event.params) {
                    // A new document's marker shows the agent steering; the user may have it.
                    Some(Signal::Hello) if (reports.paused)() && reports.texts.is_some() => {
                        let context = event.params["executionContextId"].as_i64();
                        let (connection, session) = (Arc::clone(&connection), session.clone());
                        let Some(texts) = reports.texts.clone() else {
                            continue;
                        };
                        tokio::spawn(async move {
                            let _ =
                                marker::update(&connection, &session, context, &texts, true).await;
                        });
                    }
                    Some(Signal::Hello) | None => {}
                    Some(signal) => (reports.on_signal)(signal),
                },
                _ => {}
            }
        }
    })
}

/// The tracker filters, as one paused request meets them.
struct Blocking {
    filter: Arc<TrackerFilter>,
    /// The address of the document in the request's frame, when known.
    frame_page: Option<String>,
    on_blocked: OnBlocked,
    on_document_blocked: Option<OnBlocked>,
    /// A page the lists block fails the agent's tool.
    fails_tool: bool,
}

impl Blocking {
    /// Whether the lists block the paused request; a blocked page of the tab's own frame then
    /// fails the tool with `blocked_by_filter`.
    fn blocks(&self, params: &Value, main: Option<&Mutex<Option<&'static str>>>) -> bool {
        let Some(info) = filters::request_info(params, main.is_some(), self.frame_page.as_deref())
        else {
            return false;
        };
        if !self.filter.blocks(&info) {
            return false;
        }
        (self.on_blocked)(&info.url);
        if let (Some(_), "Document", Some(blocked)) =
            (main, info.kind.as_str(), &self.on_document_blocked)
        {
            blocked(&info.url);
        }
        if let (Some(main), true, true) = (main, info.kind == "Document", self.fails_tool) {
            *lock_or_recover(main) = Some("blocked_by_filter");
        }
        true
    }
}

#[allow(clippy::too_many_arguments)]
async fn decide(
    connection: &Connection,
    session: &str,
    params: &Value,
    guard: &Guard,
    main: Option<&Mutex<Option<&'static str>>>,
    any: &Mutex<Option<&'static str>>,
    blocking: Option<Blocking>,
    ended: &CancellationToken,
) {
    let Some(request) = params["requestId"].as_str() else {
        return;
    };
    // The filter lists come first, so a blocked tracker never raises a question (FR-045).
    if blocking.is_some_and(|blocking| blocking.blocks(params, main)) {
        let _ = fetch::block(connection, session, request).await;
        return;
    }
    let paused = Paused {
        url: params["request"]["url"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        method: params["request"]["method"]
            .as_str()
            .unwrap_or("GET")
            .to_owned(),
        document: params["resourceType"] == "Document",
        main: main.is_some(),
        body: params["request"]["postData"].as_str().map(str::to_owned),
        has_body: params["request"]["hasPostData"].as_bool().unwrap_or(false),
    };
    let changing = submit::changing(&paused.method);
    // What is held only for the tracker filters (images, scripts, styles, …) needs no decision;
    // a reading fetch or XHR does, since none may reach a blocked website (FR-047).
    if !changing && !fetch::checked(params["resourceType"].as_str().unwrap_or_default()) {
        let _ = fetch::go_on(connection, session, request).await;
        return;
    }
    let document = paused.document;
    let verdict = tokio::select! {
        verdict = guard(paused) => verdict,
        // The tab closed, its frame went or the user has it back: nobody waits for the question,
        // and nothing leaves without its answer.
        () = ended.cancelled() => {
            let _ = fetch::block(connection, session, request).await;
            return;
        }
    };
    let code = match verdict {
        Verdict::Go => {
            let _ = fetch::go_on(connection, session, request).await;
            return;
        }
        Verdict::Refuse(ABANDONED) => {
            let _ = fetch::block(connection, session, request).await;
            return;
        }
        Verdict::Refuse(code) => code,
        // The guard resolves its own questions; one that still asks has no answer.
        Verdict::Ask(_) => "site_not_allowed",
    };
    // A refused reading request fails only in the page; a page or a sending request fails a tool.
    let refused = if changing {
        Some(any)
    } else if document {
        main
    } else {
        None
    };
    if let Some(refused) = refused {
        *lock_or_recover(refused) = Some(code);
    }
    let _ = fetch::block(connection, session, request).await;
}
