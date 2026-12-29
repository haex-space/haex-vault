//! The browser tools as native catalog actions (spec 065, ADR 0011, contracts/browser-tools.md).
//! One executor serves the built-in agent and the MCP access; who calls and in which approval mode
//! comes with each call. It checks the rights group `browser`, asks in Manuell before a tool that
//! changes something (the general call prompt is skipped through `confirmsItself`), keeps one
//! session per agent in [`BrowserSessions`] and starts the browser on the first call (FR-003). A
//! stop of the session ends the running call within a second (FR-016); so does the user taking
//! over, and until the user gives back, every call gets `paused` (FR-017). Only
//! `browser.takeover.request` ([`super::takeover`]) waits for that.
//!
//! Operating a page (clicking, typing, choosing, downloading, uploading) runs in [`super::act`];
//! those tools ask themselves, with the element's name and before anything is submitted.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::act::in_frames::script_routed;
use super::act::Acting;
use super::budget::{self, too_long};
use super::calls::{
    browser_error, input, new_tab, not_allowed, paused, read_tab, site_of, stopped, tab_error,
    unknown_tab, wait_for_load, wait_for_text, FollowLink, Navigate, OnTab, Open, ReadPage, Wait,
};
use super::cdp::Connection;
use super::error::BrowserError;
use super::filter_watch::FilterWatch;
use super::frames::FrameAccess;
use super::prompts::{BrowserPrompts, ClosedNotice};
use super::read;
use super::screenshot::{self, Screenshot};
use super::session::{RunningCall, Session};
use super::sessions::{BrowserSessions, NoSession};
use super::sites::{check_document, may_operate, with_scheme, Verdict};
use super::tab::TabError;
use super::{search, takeover, AgentBrowser};
use crate::caller::Caller;
use crate::chat::tools::native_action::{NativeCall, NativeError, NativeExecutor, NativeReply};
use crate::chat::tools::permission::PermissionMode;

#[path = "executor_env.rs"]
mod env_trait;
#[path = "executor_ids.rs"]
mod ids;
#[path = "executor_steps.rs"]
mod steps;

pub use env_trait::BrowserEnv;
use ids::{ASKS_WITH_ELEMENT, OPERATING, TAKEOVER};
pub use ids::{BROWSER_ACTION_IDS, CHANGING, READING};

pub(in crate::agent_browser) use steps::hide_filled;

/// How long a stopped call may take to close its questions before it is dropped (FR-016: the
/// whole stop within a second).
const STOP_GRACE: Duration = Duration::from_millis(300);

/// The executor of `browser.*`.
pub struct BrowserTools {
    env: Arc<dyn BrowserEnv>,
    browser: AgentBrowser,
    prompts: BrowserPrompts,
    closed: ClosedNotice,
    sessions: BrowserSessions,
    /// The result page of `browser.search`, the encoded query following ([`search`]).
    search_engine: String,
}

impl BrowserTools {
    pub fn new(
        env: Arc<dyn BrowserEnv>,
        browser: AgentBrowser,
        prompts: BrowserPrompts,
        closed: ClosedNotice,
        sessions: BrowserSessions,
    ) -> Self {
        browser.set_claim(sessions.claim());
        browser.set_worker_guard(sessions.worker_guard());
        browser.set_filter_watch(FilterWatch {
            filter: {
                let env = Arc::clone(&env);
                Arc::new(move || {
                    let env = Arc::clone(&env);
                    Box::pin(async move { env.filter().await })
                })
            },
            owned: sessions.owner_check(),
        });
        Self {
            env,
            browser,
            prompts,
            closed,
            sessions,
            search_engine: search::DEFAULT_ENGINE.to_owned(),
        }
    }

    /// The same tools with another search engine's result page (tests: the fixture site).
    pub fn with_search_engine(mut self, result_page: &str) -> Self {
        self.search_engine = result_page.to_owned();
        self
    }

    pub(super) fn prompt_channels(&self) -> (&BrowserPrompts, &ClosedNotice) {
        (&self.prompts, &self.closed)
    }

    async fn session(&self, caller: &Caller) -> Result<Arc<Session>, NativeError> {
        let session = self
            .sessions
            .get_or_start(caller, |id, hooks| {
                let session = Session::new(
                    id,
                    caller.clone(),
                    Arc::clone(&self.env),
                    self.prompts.clone(),
                    Arc::clone(&self.closed),
                    hooks,
                );
                session.keep_browser(self.browser.lease());
                session
            })
            .map_err(|refused| match refused {
                NoSession::NotAnAgent => not_allowed(),
                NoSession::Stopped => stopped(),
            })?;
        // The sessions bar shows the agent's name from the start.
        session.agent_name().await;
        Ok(session)
    }

    /// Ends the session of `caller`: its questions end, its tabs go back to the user.
    pub async fn end_session(&self, caller: &Caller) {
        self.sessions.end(caller).await;
    }

    pub(super) async fn connection(&self) -> Result<Arc<Connection>, NativeError> {
        let config = self.env.start_config().await;
        self.browser
            .ensure(move || config)
            .await
            .map_err(browser_error)
    }
}

#[async_trait]
impl NativeExecutor for BrowserTools {
    fn action_ids(&self) -> &'static [&'static str] {
        BROWSER_ACTION_IDS
    }

    fn confirming_action_ids(&self) -> &'static [&'static str] {
        CHANGING
    }

    /// Each external agent gets its own browser session (spec 065).
    fn serves_external_agents(&self) -> bool {
        true
    }

    /// Runs one tool; a stop of the session, or the user taking over, ends it within a second.
    /// Its questions hear that first and close, so no dialog stays behind.
    async fn run(
        &self,
        action_id: &str,
        input_value: Value,
        call: &NativeCall,
        cancel: &CancellationToken,
    ) -> Result<NativeReply, NativeError> {
        // A search is the opening of the engine's result page (FR-039).
        let (action_id, input_value) = if action_id == search::SEARCH {
            (
                "browser.open",
                search::as_open(&self.search_engine, input_value)?,
            )
        } else {
            (action_id, input_value)
        };
        let session = self.session_for(action_id, call, cancel).await?;
        // Asking to take over waits for the pause; nothing else runs in it.
        let pauses = action_id != TAKEOVER;
        if pauses && session.is_paused() {
            return Err(paused());
        }
        let running = session.call_starts();
        let refresh_tab = if OPERATING.contains(&action_id) {
            input_value
                .get("tab")
                .and_then(Value::as_str)
                .map(str::to_owned)
        } else {
            None
        };
        let ended = session.cancel.child_token();
        let forward = tokio_util::task::AbortOnDropHandle::new({
            let (cancel, ended) = (cancel.clone(), ended.clone());
            let (session, id) = (Arc::clone(&session), running.id);
            tokio::spawn(async move {
                tokio::select! {
                    _ = cancel.cancelled() => {}
                    _ = session.until_paused(), if pauses => {}
                    _ = ended.cancelled() => {}
                }
                ended.cancel();
                session.halt(id);
            })
        });
        let serving = self.serve(&session, &running, action_id, input_value, call, &ended);
        let budget = budget::worked_for(session.waits.clone(), budget::TOOL_LIMIT);
        tokio::pin!(serving, budget);
        let mut outcome = tokio::select! {
            outcome = &mut serving => outcome,
            _ = session.cancel.cancelled() => {
                let _ = tokio::time::timeout(STOP_GRACE, &mut serving).await;
                Err(stopped())
            }
            _ = session.until_paused(), if pauses => {
                let _ = tokio::time::timeout(STOP_GRACE, &mut serving).await;
                Err(paused())
            }
            _ = &mut budget => {
                // Ends the call as a stop does, so nothing stays held or allowed.
                ended.cancel();
                session.disarm();
                Err(too_long())
            }
        };
        if !ended.is_cancelled() {
            let settled = self.settle(
                &session,
                &call.caller,
                action_id,
                refresh_tab,
                &ended,
                outcome,
            );
            outcome = tokio::select! {
                outcome = settled => outcome,
                _ = session.cancel.cancelled() => Err(stopped()),
                _ = session.until_paused(), if pauses => Err(paused()),
                _ = &mut budget => { ended.cancel(); session.disarm(); Err(too_long()) },
            };
        }
        forward.abort();
        // `forward` may not have run yet.
        let stopped = cancel.is_cancelled() || (pauses && session.is_paused());
        if !stopped && !ended.is_cancelled() {
            running.finish();
        }
        if let Ok(reply) = &mut outcome {
            steps::add_page_reports(&session, reply);
        }
        session.filled().scrub_outcome(outcome)
    }
}

impl BrowserTools {
    /// The agent's session, when the call may use the browser at all.
    async fn session_for(
        &self,
        action_id: &str,
        call: &NativeCall,
        cancel: &CancellationToken,
    ) -> Result<Arc<Session>, NativeError> {
        if !crate::platform::capabilities().agent_browser {
            return Err(browser_error(BrowserError::Unsupported));
        }
        // Plan refuses first: switching the browser on would not let this call run.
        if call.mode == PermissionMode::Plan && CHANGING.contains(&action_id) {
            return Err(NativeError::new(
                "plan_mode",
                "The approval mode of this agent only lets reading actions run.",
            ));
        }
        if self.env.rights(&call.caller).await.is_none() {
            self.ask_to_switch_on(&call.caller, cancel).await?;
        }
        self.session(&call.caller).await
    }

    async fn serve(
        &self,
        session: &Arc<Session>,
        running: &RunningCall,
        action_id: &str,
        input_value: Value,
        call: &NativeCall,
        cancel: &CancellationToken,
    ) -> Result<NativeReply, NativeError> {
        // The rights now: they may have changed while the call waited for its session.
        let Some(rights) = self.env.rights(&call.caller).await else {
            return Err(not_allowed());
        };
        session.set_mode(call.mode);
        if action_id == TAKEOVER {
            return takeover::request(self, session, input_value, cancel).await;
        }
        let manual = call.mode == PermissionMode::Manual;

        // A new address is checked before anything starts: a refused one never loads, and one that
        // will ask about its website does not ask about the action as well.
        let address = match action_id {
            "browser.open" | "browser.tabs.open" => {
                Some(with_scheme(&input::<Open>(input_value.clone())?.url))
            }
            "browser.navigate" => {
                let to = input::<Navigate>(input_value.clone())?.to;
                (!matches!(to.as_str(), "back" | "forward" | "reload")).then(|| with_scheme(&to))
            }
            _ => None,
        };
        if let Some(address) = &address {
            let verdict = check_document(
                address,
                &rights.sites,
                rights.all,
                &session.once_allowed_sites(),
                call.mode != PermissionMode::Plan,
            );
            match verdict {
                Verdict::Refuse(code) => return Err(tab_error(TabError::Refused(code))),
                Verdict::Go if manual => {
                    self.confirm(
                        session,
                        action_id,
                        address.clone(),
                        Some(site_of(address)),
                        cancel,
                    )
                    .await?;
                }
                _ => {}
            }
        } else if manual && CHANGING.contains(&action_id) && !ASKS_WITH_ELEMENT.contains(&action_id)
        {
            self.confirm(session, action_id, input_value.to_string(), None, cancel)
                .await?;
        }

        // Starting the browser has limits of its own, and is not cut off half way.
        let connection = {
            let _wait = session.waits.begin();
            self.connection().await?
        };
        let mut tabs = session.tabs_of(&connection).await;
        running.operates(cancel)?;
        let access = FrameAccess {
            session,
            rights: &rights,
        };
        let reply = match action_id {
            "browser.open" | "browser.tabs.open" => {
                let url = address.unwrap_or_default();
                let reuse = action_id == "browser.open";
                let id = match tabs
                    .current
                    .clone()
                    .filter(|id| reuse && tabs.get(id).is_some())
                {
                    Some(id) => id,
                    None => new_tab(&connection, session, &mut tabs).await?,
                };
                tabs.current = Some(id.clone());
                let tab = tabs.get(&id).ok_or_else(|| unknown_tab(&id))?;
                tab.go(&url).await.map_err(tab_error)?;
                read_tab(&connection, tab, 0, None, &access).await?
            }
            "browser.page.read" => {
                let ReadPage { tab, from, section } = input(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                read_tab(&connection, tab, from, section, &access).await?
            }
            "browser.page.screenshot" => {
                let call: Screenshot = input(input_value)?;
                let tab = tabs.get(&call.tab).ok_or_else(|| unknown_tab(&call.tab))?;
                // A refused screenshot leaves no view, so no position is used after it (FR-022).
                if let Err(refused) = session.filled().allows_screenshots() {
                    tab.set_view(None);
                    return Err(refused);
                }
                screenshot::take(&connection, tab, &access, call).await?
            }
            "browser.navigate" => {
                let Navigate { tab, to } = input(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                match to.as_str() {
                    "back" => tab.step(true).await,
                    "forward" => tab.step(false).await,
                    "reload" => tab.reload().await,
                    url => tab.go(&with_scheme(url)).await,
                }
                .map_err(tab_error)?;
                read_tab(&connection, tab, 0, None, &access).await?
            }
            "browser.follow_link" => {
                let FollowLink { tab, element } = input(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                let link = script_routed(&connection, tab, json!({ "hrefOf": element }))
                    .await
                    .map_err(browser_error)?;
                let Some(href) = link["href"].as_str() else {
                    return Err(browser_error(BrowserError::Protocol(
                        "element_gone".to_owned(),
                    )));
                };
                // Following a link operates the page (FR-008).
                let here = link["url"].as_str().unwrap_or_default();
                if !may_operate(
                    here,
                    &rights.sites,
                    rights.all,
                    &session.once_allowed_sites(),
                ) {
                    return Err(NativeError::new(
                        "read_only_site",
                        "The agent may only read this website, not operate it.",
                    ));
                }
                if let Verdict::Refuse(code) = session.check(href).await {
                    return Err(tab_error(TabError::Refused(code)));
                }
                tab.go(href).await.map_err(tab_error)?;
                read_tab(&connection, tab, 0, None, &access).await?
            }
            "browser.tabs.list" => {
                let mut list = Vec::new();
                for tab in &tabs.open {
                    let raw = read::raw(&connection, &tab.session, None)
                        .await
                        .unwrap_or_default();
                    list.push(
                        json!({ "tab": tab.id, "site": site_of(&raw.url), "title": raw.title }),
                    );
                }
                json!({ "untrusted_page_content": { "tabs": list }, "note": read::NOTE }).into()
            }
            "browser.wait" => {
                let Wait { tab, until, text } = input(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                if until == "text" {
                    let wanted = text.filter(|text| !text.trim().is_empty()).ok_or_else(|| {
                        NativeError::invalid_input(Some("text"), "the text to wait for")
                    })?;
                    wait_for_text(tab, &wanted).await?;
                } else if until == "load" {
                    wait_for_load(tab).await?;
                } else {
                    return Err(NativeError::invalid_input(Some("for"), "load or text"));
                }
                read_tab(&connection, tab, 0, None, &access).await?
            }
            "browser.click"
            | "browser.click_at"
            | "browser.drag"
            | "browser.type"
            | "browser.press_key"
            | "browser.hover"
            | "browser.scroll"
            | "browser.media"
            | "browser.select"
            | "browser.download"
            | "browser.upload"
            | "browser.credentials.fill"
            | "browser.entry.fill"
            | "browser.credentials.create" => {
                let acting = Acting {
                    tools: self,
                    connection: &connection,
                    session,
                    rights: &rights,
                    mode: call.mode,
                    cancel,
                };
                acting.run(action_id, input_value, &tabs).await?
            }
            "browser.tabs.close" => {
                let OnTab { tab } = input(input_value)?;
                let index = tabs
                    .open
                    .iter()
                    .position(|open| open.id == tab)
                    .ok_or_else(|| unknown_tab(&tab))?;
                if tabs.current.as_deref() == Some(tab.as_str()) {
                    tabs.current = None;
                }
                session.forget_targets(&tab);
                tabs.open.remove(index).close().await;
                json!({ "tab": tab, "closed": true }).into()
            }
            _ => return Err(NativeError::new("not_allowed", "unknown browser tool")),
        };
        let site = reply.target.clone().unwrap_or_default();
        session.note(&tabs, Some((action_id, site)));
        Ok(reply)
    }
}
