//! One agent's browser session (spec 065, data-model.md "Im Speicher"): its tabs (at most
//! [`MAX_TABS`], FR-029), the websites allowed once (FR-007), the approval mode of its last call
//! and its last action. Its tabs belong to one run of the browser; when the browser started anew,
//! they are gone ([`Session::tabs_of`]).
//!
//! The website check of every document of its tabs runs here ([`Session::check`]): a website of
//! the agent's rights loads, any other asks the user once, or is refused in Plan. So does the
//! question before a request that may change something on a website ([`Session::check_request`],
//! research R5 step 2): it asks for that one request, in Manuell and Auto, unless the user just
//! allowed the action that sent it ([`Session::arm`]); it is refused in Plan.
//!
//! The session lives in the registry of [`super::sessions`]; what it shows the user (agent, tabs,
//! last action, FR-015) it keeps outside its tabs' lock, so the sessions bar never waits for a
//! running call; so does it keep which targets are its tabs and their frames, so a tab their pages
//! open finds its session while the call that opened it still runs ([`super::new_tab`]). When the
//! user stops it, its tabs go back to the user ([`Session::end`]); while the user has taken over,
//! the agent waits (session_pause.rs).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use tokio::sync::{Notify, OnceCell};
use tokio_util::sync::CancellationToken;

use super::budget::UserWaits;
use super::cdp::Connection;
use super::executor::BrowserEnv;
use super::prompts::{BrowserPrompts, ClosedNotice};
use super::redaction::Filled;
use super::sessions::{BrowserLastAction, BrowserPause, BrowserTabView, SessionHooks};
use super::sites::Site;
use super::tab::Tab;
use super::Lease;
use crate::agent_profiles::Subject;
use crate::caller::Caller;
use crate::chat::tools::permission::PermissionMode;
use crate::locks::lock_or_recover;

#[path = "session_checks.rs"]
mod checks;
#[path = "session_grants.rs"]
mod grants;
#[path = "session_halt.rs"]
mod halt;
#[path = "session_pause.rs"]
mod pause;

pub(super) use halt::RunningCall;
pub use pause::Front;

mod page_events;
mod tab_hooks;
mod tab_tracking;

/// The most agent tabs one session has (FR-029).
pub const MAX_TABS: usize = 5;

/// What the session of one agent keeps.
pub struct Session {
    /// Names the session for the window; never shown to an agent.
    pub id: String,
    pub caller: Caller,
    once: Mutex<BTreeSet<Site>>,
    mode: Mutex<PermissionMode>,
    /// One question at a time, so frames of the same new website ask once.
    pub(super) asking: tokio::sync::Mutex<()>,
    pub tabs: tokio::sync::Mutex<Tabs>,
    env: Arc<dyn BrowserEnv>,
    prompts: BrowserPrompts,
    closed: ClosedNotice,
    /// Ends the questions and the running call of this session when it ends.
    pub cancel: CancellationToken,
    hooks: SessionHooks,
    /// The agent's name as it claims it; empty for the built-in agent.
    agent: OnceCell<String>,
    name_notified: AtomicBool,
    /// A page went fullscreen and haex-vault sent it back; the next result says so (FR-055).
    fullscreen_refused: AtomicBool,
    /// Tabs a page opened that closed themselves because the filters blocked their page; the next
    /// result tells the agent.
    popups_closed: AtomicU32,
    /// What the consent script found since the last result: 0 nothing, 1 declined, 2 a banner it
    /// could not decline, 3 a consent wall.
    consent: AtomicU8,
    /// What the sessions bar shows.
    shown: Mutex<Shown>,
    /// Submit grants and their first new tab, when the action opens one.
    armed: Mutex<grants::SubmitGrants>,
    /// Open questions and other waits that are not the page's: they do not count to a tool's time
    /// limit, and an action waits for the open questions before it reports.
    pub(super) waits: UserWaits,
    /// Dialogs of pages that were dismissed since the last result.
    dialogs: Mutex<Vec<serde_json::Value>>,
    /// The call that operates the pages, and whether it was cancelled.
    page_call: Mutex<halt::PageCall>,
    /// Popup targets claimed from the browser but not yet adopted or closed.
    pending_opened_tabs: AtomicUsize,
    opened_tabs_changed: Notify,
    /// The last tab number given out.
    numbered: AtomicU32,
    /// Targets and their tab ids; `None` reserves the one tool-created tab being opened under `tabs`.
    targets: Mutex<BTreeMap<Option<String>, String>>,
    /// The model that opened each page; CDP callbacks use this after the chat turn has ended.
    tab_subjects: Mutex<BTreeMap<String, Option<Subject>>>,
    /// Who has the browser: `None` while the agent steers, else why the user has it.
    pause: tokio::sync::watch::Sender<Option<BrowserPause>>,
    /// One taking over or giving back at a time, the markers' change included.
    steering: Arc<tokio::sync::Mutex<()>>,
    own_input: Mutex<pause::OwnInput>,
    /// The last page each tab loaded while the user had the browser, perhaps still on its way.
    loaded_while_paused: Mutex<BTreeMap<String, String>>,
    /// What haex-vault filled from the password manager; it never flows back (research R7).
    filled: Mutex<Filled>,
    /// Requests the tracker filters blocked, by the website they went to (FR-045).
    blocked: Mutex<BTreeMap<String, u32>>,
    /// Keeps the browser running while the session lasts (FR-003).
    lease: Mutex<Option<Lease>>,
}

#[derive(Default)]
struct Shown {
    tabs: Vec<BrowserTabView>,
    last_action: Option<BrowserLastAction>,
}

/// The tabs of a session.
#[derive(Default)]
pub struct Tabs {
    pub open: Vec<Tab>,
    /// The tab `browser.open` uses.
    pub current: Option<String>,
    /// The run of the browser the tabs belong to.
    run: Option<Weak<Connection>>,
}

impl Tabs {
    pub fn get(&self, id: &str) -> Option<&Tab> {
        self.open.iter().find(|tab| tab.id == id)
    }
}

impl Session {
    pub fn remember_tab_subject(&self, tab: &str, subject: Option<Subject>) {
        lock_or_recover(&self.tab_subjects)
            .entry(tab.to_owned())
            .or_insert(subject);
    }

    pub fn tab_subject(&self, tab: &str) -> Option<Subject> {
        lock_or_recover(&self.tab_subjects)
            .get(tab)
            .cloned()
            .flatten()
    }

    pub fn inherit_tab_subject(&self, tab: &str, opener: &str) {
        self.remember_tab_subject(tab, self.tab_subject(opener));
    }

    pub fn new(
        id: String,
        caller: Caller,
        env: Arc<dyn BrowserEnv>,
        prompts: BrowserPrompts,
        closed: ClosedNotice,
        hooks: SessionHooks,
    ) -> Arc<Self> {
        Arc::new(Self {
            id,
            caller,
            once: Mutex::default(),
            mode: Mutex::new(PermissionMode::Manual),
            asking: tokio::sync::Mutex::new(()),
            tabs: tokio::sync::Mutex::default(),
            env,
            prompts,
            closed,
            cancel: CancellationToken::new(),
            hooks,
            agent: OnceCell::new(),
            name_notified: AtomicBool::new(false),
            fullscreen_refused: AtomicBool::new(false),
            popups_closed: AtomicU32::new(0),
            consent: AtomicU8::new(0),
            armed: Mutex::default(),
            waits: UserWaits::default(),
            dialogs: Mutex::default(),
            page_call: Mutex::default(),
            pending_opened_tabs: AtomicUsize::new(0),
            opened_tabs_changed: Notify::new(),
            numbered: AtomicU32::new(0),
            targets: Mutex::default(),
            tab_subjects: Mutex::default(),
            shown: Mutex::default(),
            pause: tokio::sync::watch::Sender::new(None),
            steering: Arc::default(),
            own_input: Mutex::default(),
            loaded_while_paused: Mutex::default(),
            filled: Mutex::default(),
            blocked: Mutex::default(),
            lease: Mutex::default(),
        })
    }

    /// Holds `lease` until the session ends.
    pub(super) fn keep_browser(&self, lease: Lease) {
        *lock_or_recover(&self.lease) = Some(lease);
    }

    /// Remembers `values` haex-vault filled into a page of this session: from now on they are removed
    /// from every reply, and screenshots stay refused for the rest of the session (research R7).
    pub fn note_filled<'a>(&self, values: impl IntoIterator<Item = &'a str>) {
        let mut filled = lock_or_recover(&self.filled);
        for value in values {
            filled.add(value);
        }
    }

    /// What this session filled so far.
    pub fn filled(&self) -> Filled {
        lock_or_recover(&self.filled).clone()
    }

    /// The agent's name as it claims it; empty for the built-in agent.
    pub async fn agent_name(&self) -> String {
        let name = self
            .agent
            .get_or_init(|| self.env.agent_name(&self.caller))
            .await
            .clone();
        if !self.name_notified.swap(true, Ordering::Relaxed) {
            // Notify after OnceCell has published the name so the window's immediate query sees it.
            (self.hooks.changed)();
        }
        name
    }

    /// Notes the approval mode of the current call; the website check uses the latest.
    pub fn set_mode(&self, mode: PermissionMode) {
        *lock_or_recover(&self.mode) = mode;
    }

    /// The websites this session was allowed to visit once.
    pub fn once_allowed_sites(&self) -> BTreeSet<Site> {
        lock_or_recover(&self.once).clone()
    }

    pub(super) fn mode(&self) -> PermissionMode {
        *lock_or_recover(&self.mode)
    }

    /// Ends the session: its questions and running call end, and its tabs go back to the user,
    /// open, without marker and without haex-vault's check (FR-016).
    pub async fn end(&self) {
        self.cancel.cancel();
        let blocked = self.blocked();
        if !blocked.is_empty() {
            let total: u32 = blocked.values().sum();
            log::info!(
                "agent browser: the tracker filters blocked {total} requests of a session: {blocked:?}"
            );
        }
        let tabs = std::mem::take(&mut self.tabs.lock().await.open);
        self.targets().clear();
        futures::future::join_all(
            tabs.into_iter()
                .map(|tab| async move { tab.release().await }),
        )
        .await;
        lock_or_recover(&self.lease).take();
    }
}
