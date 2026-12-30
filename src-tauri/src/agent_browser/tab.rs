//! One agent tab (spec 065, contracts/agent-browser.md "Je Agenten-Tab"): a page target haex-vault
//! created and attached to in flat mode. Every document it loads, the page itself, a redirect and
//! each frame alike, is paused through `Fetch` until the website check of research R9 has decided,
//! and so is every request that may change something on a website (research R5 step 2), until the
//! user allowed it ([`Guard`]); frames in their own process attach, wait for haex-vault and get the same
//! checks. A tab a page of an agent tab opens waits for haex-vault too ([`Tab::adopt`]); its session
//! decides whether it becomes an agent tab.
//!
//! Reading happens in haex-vault's own world ([`super::read`]); the element numbers are those of the
//! reading script and hold until the document changes. The same world shows the marker
//! ([`super::marker`]) while the agent steers the tab, and as paused while the user has it
//! ([`Tab::show_marker`], and for each new document through [`TabHooks::paused`]);
//! [`Tab::release`] gives the tab back to the user, open and unchecked.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::task::JoinHandle;

use super::cdp::{fetch, network, page, runtime, target, Connection, Event};
use super::consent;
use super::error::{BrowserError, Result};
use super::filters::LiveFilter;
use super::frames::FrameSlice;
use super::marker::{self, MarkerTexts, Signal};
use super::sites::Verdict;
use super::tab_watch::{watch, FrameSessions, Reports};
use super::view::View;
use crate::locks::lock_or_recover;

mod loading;

/// How long a page may take to load before a tool gives up (FR-030).
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a page has after a click or an Enter to begin loading a new document.
const SETTLE: Duration = Duration::from_secs(1);

/// How long each step of giving a tab back may take; a busy page must not hold up a stop.
const RELEASE_STEP: Duration = Duration::from_secs(1);

/// A request the tab holds until haex-vault has decided about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paused {
    pub url: String,
    pub method: String,
    /// A document: a page or a frame.
    pub document: bool,
    /// Of the tab's own frame, not of a frame in it.
    pub main: bool,
    /// The body, when the browser hands it over.
    pub body: Option<String>,
    /// Whether the request has a body, even when Chromium cannot expose it as text.
    pub has_body: bool,
}

/// Why a page's request is blocked when its call is over: nobody is told, so that the next call
/// of the tab does not fail for it.
pub(super) const ABANDONED: &str = "abandoned";

/// Decides about a held request; may ask the user, so it may take minutes.
pub type Guard = Arc<dyn Fn(Paused) -> BoxFuture<'static, Verdict> + Send + Sync>;

/// What the user's "Stoppen" in the marker does.
pub type OnStop = Arc<dyn Fn() + Send + Sync>;

/// Hears what the marker reports: its buttons and the user's own input.
pub type OnSignal = Arc<dyn Fn(Signal) + Send + Sync>;

/// Hears of each target of a tab, its own and those of its frames, by target id.
pub type OnTarget = Arc<dyn Fn(&str) + Send + Sync>;

/// Whether the user has the browser now.
pub type IsPaused = Arc<dyn Fn() -> bool + Send + Sync>;

/// Hears of a request the tracker filters blocked, by the address it went to.
pub type OnBlocked = Arc<dyn Fn(&str) + Send + Sync>;

/// Hears of a dialog of the page that was dismissed, by the parameters of
/// `Page.javascriptDialogOpening`.
pub type OnDialog = Arc<dyn Fn(&Value) + Send + Sync>;

/// What a tab shows and reports to its session: the marker's texts and state, what the marker
/// reports, the targets whose new tabs belong to the session, and the tracker filters (research
/// R16) with where their blocks are reported.
pub struct TabHooks {
    pub texts: MarkerTexts,
    pub paused: IsPaused,
    pub on_signal: OnSignal,
    pub on_target: OnTarget,
    /// The tracker filters, asked per request; `None` while blocking is off.
    pub filter: Option<LiveFilter>,
    pub on_blocked: OnBlocked,
    /// Hears of a page of the tab's own frame the filters blocked: a tab a page opened for an
    /// advertisement closes itself then.
    pub on_document_blocked: Option<OnBlocked>,
    pub on_dialog: OnDialog,
    /// Whether the optional cookies of consent banners are declined (FR-065, FR-066).
    pub consent: bool,
}

/// What the sessions bar shows of a tab: the website and title of the page the agent last saw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageInfo {
    pub site: String,
    pub title: String,
}

/// One agent tab.
pub struct Tab {
    /// `t1`, `t2`, … per session; never an id of the browser.
    pub id: String,
    pub target: String,
    pub session: String,
    connection: Arc<Connection>,
    /// The last document the guard refused in this tab, or a file chooser an action tried to
    /// open, as the code an agent sees.
    refused: Arc<Mutex<Option<&'static str>>>,
    page: Mutex<PageInfo>,
    /// Which element numbers of the last reading belong to which frame (FR-053).
    frames: Mutex<Vec<FrameSlice>>,
    /// What the last screenshot showed; positions of tools are checked against it (FR-058).
    view: Mutex<Option<View>>,
    texts: MarkerTexts,
    frame_sessions: FrameSessions,
    guard_task: JoinHandle<()>,
}

impl Tab {
    /// Creates a tab on `about:blank` whose documents `guard` checks and which shows the marker.
    pub async fn open(
        connection: &Arc<Connection>,
        id: String,
        guard: Guard,
        hooks: TabHooks,
    ) -> Result<Self> {
        let target = target::create(connection).await?;
        let session = target::attach(connection, &target).await?;
        Self::set_up(connection, id, target, session, guard, hooks, false).await
    }

    /// Takes over the new tab `target` a page opened, attached as `session` and waiting for haex-vault
    /// (research R9): set up like [`Tab::open`]. It goes on once its requests are held, since its
    /// page may only start then; `guard` sees its first document, and the rest of the set-up
    /// finishes once that is decided.
    pub async fn adopt(
        connection: &Arc<Connection>,
        id: String,
        target: String,
        session: String,
        guard: Guard,
        hooks: TabHooks,
    ) -> Result<Self> {
        Self::set_up(connection, id, target, session, guard, hooks, true).await
    }

    async fn set_up(
        connection: &Arc<Connection>,
        id: String,
        target: String,
        session: String,
        guard: Guard,
        hooks: TabHooks,
        waiting: bool,
    ) -> Result<Self> {
        let events = connection.subscribe(Some(&session));
        let refused = Arc::new(Mutex::new(None));
        let filter = hooks.filter.clone();
        let on_target = Arc::clone(&hooks.on_target);
        let blocking = filter.is_some();
        let consent = hooks.consent;
        let paused = Arc::clone(&hooks.paused);
        let frame_sessions = FrameSessions::default();
        let guard_task = tokio::spawn(watch(
            Arc::clone(connection),
            session.clone(),
            Some(target.clone()),
            events,
            guard,
            Arc::clone(&refused),
            Reports {
                texts: Some(hooks.texts.clone()),
                paused: hooks.paused,
                on_signal: hooks.on_signal,
                on_target: Arc::clone(&on_target),
                filter,
                initial_pages: Default::default(),
                on_blocked: hooks.on_blocked,
                on_document_blocked: hooks.on_document_blocked,
                on_dialog: Some(hooks.on_dialog),
                consent,
                frame_sessions: Arc::clone(&frame_sessions),
                skip: None,
            },
        ));
        let setup = async {
            fetch::hold_requests(connection, &session, blocking).await?;
            // The browser-wide filter watch may bypass targets held by a session. Claim only after
            // this tab has its own request interception in place.
            on_target(&target);
            target::attach_frames(connection, &session).await?;
            // A waiting page goes on with the bypass already sent, so its first request has it.
            let bypass = network::bypass_service_workers(connection, &session);
            if waiting {
                let (bypassed, resumed) =
                    tokio::join!(bypass, runtime::run_if_waiting(connection, &session));
                bypassed?;
                resumed?;
            } else {
                bypass.await?;
            }
            // The browser holds these until the page that is loading has committed; the marker
            // then also shows in the document already there.
            page::enable(connection, &session).await?;
            page::intercept_file_chooser(connection, &session, !paused()).await?;
            marker::install(connection, &session, &hooks.texts).await?;
            if consent {
                consent::install(connection, &session).await?;
            }
            Ok(())
        }
        .await;
        if let Err(error) = setup {
            guard_task.abort();
            let _ = target::close(connection, &target).await;
            return Err(error);
        }
        Ok(Self {
            id,
            target,
            session,
            connection: Arc::clone(connection),
            refused,
            page: Mutex::default(),
            frames: Mutex::default(),
            view: Mutex::default(),
            texts: hooks.texts,
            frame_sessions,
            guard_task,
        })
    }

    /// The page the agent last saw in this tab.
    pub fn page(&self) -> PageInfo {
        lock_or_recover(&self.page).clone()
    }

    /// Remembers which numbers of the page just read belong to which frame.
    pub(super) fn set_frames(&self, frames: Vec<FrameSlice>) {
        *lock_or_recover(&self.frames) = frames;
    }

    /// Remembers what a screenshot showed, or forgets it (`None`).
    pub(super) fn set_view(&self, view: Option<View>) {
        *lock_or_recover(&self.view) = view;
    }

    /// What the last screenshot showed; the tools with a position check against it.
    pub(super) fn view(&self) -> Option<View> {
        lock_or_recover(&self.view).clone()
    }

    /// The frames that had elements in the last reading.
    pub(super) fn frames(&self) -> Vec<FrameSlice> {
        lock_or_recover(&self.frames).clone()
    }

    pub fn set_page(&self, page: PageInfo) {
        *lock_or_recover(&self.page) = page;
    }

    /// The events of the tab from now on, taken before an action so nothing it sets off is missed.
    pub fn events(&self) -> UnboundedReceiver<Event> {
        self.connection.subscribe(Some(&self.session))
    }

    /// Scrolls by most of a screen, or brings element `n` into view (`element_gone` when there is
    /// no such element any more).
    pub async fn scroll(&self, down: bool, element: Option<u32>) -> Result<()> {
        let args = match element {
            Some(n) => serde_json::json!({ "scrollTo": n }),
            None => serde_json::json!({ "scrollBy": if down { 1 } else { -1 } }),
        };
        let reply = super::read::script(&self.connection, &self.session, &args).await?;
        if reply.get("gone") == Some(&Value::Bool(true)) {
            return Err(BrowserError::Protocol("element_gone".to_owned()));
        }
        Ok(())
    }

    /// The text of the page now, for waiting on it.
    pub async fn text(&self) -> Result<String> {
        let raw = super::read::raw(&self.connection, &self.session, None).await?;
        Ok(raw.text)
    }

    /// Shows the marker of the current document as paused while the user has the tab, or as
    /// steered by the agent. A page waiting for a slow document answers only once it is there.
    pub async fn show_marker(&self, paused: bool) -> Result<()> {
        // The user's own clicks open the file chooser; the agent's never do.
        let mut sessions: Vec<String> = lock_or_recover(&self.frame_sessions)
            .iter()
            .cloned()
            .collect();
        sessions.push(self.session.clone());
        for session in sessions {
            if let Err(error) =
                page::intercept_file_chooser(&self.connection, &session, !paused).await
            {
                log::debug!("agent browser: changing the file chooser: {error}");
            }
        }
        marker::update(&self.connection, &self.session, None, &self.texts, paused).await
    }

    /// The address of the tab's page now, from the browser, so a slow page does not hold it up.
    pub async fn url(&self) -> Result<String> {
        target::url(&self.connection, &self.target).await
    }

    /// Brings the tab to the front of its window.
    pub async fn activate(&self) -> Result<()> {
        target::activate(&self.connection, &self.target).await
    }

    /// Closes the tab in the browser.
    pub async fn close(self) {
        self.guard_task.abort();
        let _ = target::close(&self.connection, &self.target).await;
    }

    /// Gives the tab back to the user (FR-016): what the agent was loading stops, the tab stays
    /// open, the marker leaves it, and with haex-vault's session of it go the website check and the
    /// binding.
    pub async fn release(self) {
        self.guard_task.abort();
        let (connection, session) = (&self.connection, self.session.as_str());
        let steps = [
            (
                "stopping the page",
                tokio::time::timeout(RELEASE_STEP, page::stop_loading(connection, session)).await,
            ),
            (
                "removing the marker",
                tokio::time::timeout(RELEASE_STEP, marker::remove(connection, session)).await,
            ),
            (
                "stopping the cookie banner script",
                tokio::time::timeout(RELEASE_STEP, consent::stop(connection, session)).await,
            ),
            (
                "leaving the tab",
                tokio::time::timeout(RELEASE_STEP, target::detach(connection, session)).await,
            ),
        ];
        for (step, outcome) in steps {
            match outcome {
                Ok(Ok(())) => {}
                Ok(Err(error)) => log::debug!("agent browser: {step}: {error}"),
                Err(_) => log::debug!("agent browser: {step}: no answer"),
            }
        }
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        self.guard_task.abort();
    }
}

/// Why loading a page failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabError {
    /// The website check refused the document (`site_not_allowed`, `blocked_address`).
    Refused(&'static str),
    /// Not loaded within [`LOAD_TIMEOUT`].
    Timeout,
    Browser(BrowserError),
}

impl From<BrowserError> for TabError {
    fn from(error: BrowserError) -> Self {
        Self::Browser(error)
    }
}
