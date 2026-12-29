//! Operating a page (spec 065 US2, research R4, R5): clicking, typing and choosing. Clicks and
//! typing are real input events at the element the reading script numbered; choosing sets a
//! selection list from haex-vault's world. A website the agent may only read refuses all of it
//! (`read_only_site`, FR-008).
//!
//! Each action asks once at most (contracts/browser-tools.md "Freigabe"): in Manuell before it
//! changes something, in Manuell and Auto before it submits (research R5 step 1). A submit the user
//! allowed lets exactly its next changing request go ([`Session::arm`]); any other such request
//! asks on its own (step 2). The action reports after the page settled and every question it set
//! off is answered. Its input is haex-vault's own ([`Session::own`]): the marker's report of it does
//! not pause the agent.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::calls::{
    browser_error, input as parsed, site_of, tab_error, unknown_tab, Click, ClickAt, Drag,
    EntryFill, FillLogin, Hover, Media, NewLogin, PressKey, Scroll, Select, TypeText, Upload,
};
use super::cdp::{input, Connection, Event};
use super::error::BrowserError;
use super::executor::BrowserTools;
use super::frames;
use super::personal::{personal_hint, FormField};
use super::prompts::{need, BrowserPromptKind, BrowserQuestion, Effect, Need};
use super::read;
use super::session::{Session, Tabs};
use super::sites::may_operate;
use super::submit::{element_asks, shown, BrowserField, Facts};
use super::tab::Tab;
use crate::chat::tools::native_action::{NativeError, NativeReply};
use crate::chat::tools::permission::PermissionMode;
use crate::mcp_server::grants::BrowserRights;

#[path = "act_credentials.rs"]
pub(super) mod credentials;
#[path = "act_entry_docs.rs"]
mod entry_docs;
#[path = "act_entry_fill.rs"]
pub(super) mod entry_fill;
#[path = "act_files.rs"]
mod files;
#[path = "act_frames.rs"]
pub(super) mod in_frames;
#[path = "act_input.rs"]
mod keyboard;
#[path = "act_new_login.rs"]
pub(super) mod new_login;
#[path = "act_pointer.rs"]
mod pointer;
#[path = "act_type.rs"]
mod typing;

/// How long a question has to take before the page is looked at again: it may have moved on while
/// the user thought.
const THOUGHT: Duration = Duration::from_millis(250);

/// What the reading script reports about the element of a number.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Target {
    gone: bool,
    x: f64,
    y: f64,
    kind: String,
    name: String,
    facts: Facts,
    /// Of the element's form: name, value, secret, declared kind.
    fields: Vec<FormField>,
    default_submit: String,
    form_autocomplete: String,
    url: String,
    not_field: bool,
    /// For the focused element: nothing but the page has the focus.
    none: bool,
    /// The element is a frame: what happens in it belongs to the website inside, not to `url`.
    frame: bool,
    not_select: bool,
    no_option: bool,
    /// For `browser.media`: the element is no player.
    not_media: bool,
    /// For an upload: no file field belongs to the element; else the field's `name`.
    not_file: bool,
    field: String,
    /// For a point: the number of the element under it in the page's own list (research R22).
    n: Option<u32>,
}

/// One call that operates a page.
pub(super) struct Acting<'a> {
    pub tools: &'a BrowserTools,
    pub connection: &'a Arc<Connection>,
    pub session: &'a Arc<Session>,
    pub rights: &'a BrowserRights,
    pub mode: PermissionMode,
    pub cancel: &'a CancellationToken,
}

impl Target {
    /// Whether `self` and `other` are the same element, as far as a question could tell. What a
    /// question showed counts too: the website and, for a submit, the form's data. A value
    /// changed while the question was open must not go out under the approval.
    fn same(&self, other: &Target) -> bool {
        self.none == other.none
            && self.frame == other.frame
            && self.kind == other.kind
            && self.name == other.name
            && self.field == other.field
            && self.url == other.url
            && self.facts == other.facts
            && self.fields == other.fields
            && self.default_submit == other.default_submit
            && self.form_autocomplete == other.form_autocomplete
    }
}

fn element_gone() -> NativeError {
    browser_error(BrowserError::Protocol("element_gone".to_owned()))
}

fn view_changed() -> NativeError {
    NativeError::new(
        "view_changed",
        "The page changed before the action. Read the page again.",
    )
}

/// What a click on the element of `target` is as a question: a submit with the form it sends when
/// the click would send one, else a change; a point with no element is a change.
fn click_effect(target: &Target) -> (Effect, Vec<BrowserField>) {
    let asks = !target.none
        && (element_asks(&target.kind, &target.facts, &target.name, &target.fields)
            || (target.facts.form && personal_hint(&target.form_autocomplete)));
    if asks {
        (Effect::Submit, shown_fields(&target.fields))
    } else {
        (Effect::Change, Vec::new())
    }
}

fn shown_fields(fields: &[FormField]) -> Vec<BrowserField> {
    fields
        .iter()
        .take(30)
        .map(|(name, value, secret, _)| shown(name, value, *secret))
        .collect()
}

impl Acting<'_> {
    /// Runs `browser.click`, `browser.type`, `browser.select`, `browser.download`,
    /// `browser.upload`, `browser.credentials.fill`, `browser.credentials.create` or
    /// `browser.entry.fill` on one of `tabs`.
    pub async fn run(
        &self,
        action_id: &str,
        input_value: Value,
        tabs: &Tabs,
    ) -> Result<NativeReply, NativeError> {
        match action_id {
            "browser.click" => {
                let Click { tab, element } = parsed(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                self.click(tab, element).await
            }
            "browser.type" => {
                let TypeText {
                    tab,
                    element,
                    text,
                    submit,
                    mode,
                } = parsed(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                self.type_text(tab, element, &text, submit, mode.as_deref())
                    .await
            }
            "browser.press_key" => {
                let call: PressKey = parsed(input_value)?;
                let tab = tabs.get(&call.tab).ok_or_else(|| unknown_tab(&call.tab))?;
                self.press_key(tab, call).await
            }
            "browser.hover" => {
                let call: Hover = parsed(input_value)?;
                let tab = tabs.get(&call.tab).ok_or_else(|| unknown_tab(&call.tab))?;
                match (call.element, call.x.is_some() || call.y.is_some()) {
                    (Some(element), false) => self.hover(tab, element).await,
                    (None, true) => self.hover_at(tab, &call).await,
                    _ => Err(NativeError::invalid_input(
                        Some("element"),
                        "an element, or x and y",
                    )),
                }
            }
            "browser.click_at" => {
                let call: ClickAt = parsed(input_value)?;
                let tab = tabs.get(&call.tab).ok_or_else(|| unknown_tab(&call.tab))?;
                self.click_at(tab, call).await
            }
            "browser.drag" => {
                let call: Drag = parsed(input_value)?;
                let tab = tabs.get(&call.tab).ok_or_else(|| unknown_tab(&call.tab))?;
                self.drag(tab, call).await
            }
            "browser.media" => {
                let call: Media = parsed(input_value)?;
                let tab = tabs.get(&call.tab).ok_or_else(|| unknown_tab(&call.tab))?;
                self.media(tab, call).await
            }
            "browser.scroll" => {
                let call: Scroll = parsed(input_value)?;
                let tab = tabs.get(&call.tab).ok_or_else(|| unknown_tab(&call.tab))?;
                self.scroll(tab, call).await
            }
            "browser.download" => {
                let Click { tab, element } = parsed(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                self.download(tab, element).await
            }
            "browser.credentials.fill" => {
                let FillLogin { tab, form } = parsed(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                self.fill_credentials(tab, form).await
            }
            "browser.entry.fill" => {
                let EntryFill { tab, form, purpose } = parsed(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                self.fill_entry(tab, form, &purpose).await
            }
            "browser.credentials.create" => {
                let NewLogin {
                    tab,
                    element,
                    username,
                } = parsed(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                self.create_credentials(tab, element, &username).await
            }
            "browser.upload" => {
                let Upload { tab, element, path } = parsed(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                self.upload(tab, element, &path).await
            }
            _ => {
                let Select {
                    tab,
                    element,
                    value,
                } = parsed(input_value)?;
                let tab = tabs.get(&tab).ok_or_else(|| unknown_tab(&tab))?;
                self.select(tab, element, &value).await
            }
        }
    }

    async fn target(&self, tab: &Tab, mut args: Value) -> Result<Target, NativeError> {
        // A number of a frame runs in that frame (FR-053).
        if let Some(slice) = frames::route(&tab.frames(), &mut args) {
            return self.target_in_frame(tab, &slice, &args).await;
        }
        let reply = read::script(self.connection, &tab.session, &args)
            .await
            .map_err(browser_error)?;
        let target: Target = serde_json::from_value(reply)
            .map_err(|error| browser_error(BrowserError::Protocol(error.to_string())))?;
        if target.gone {
            return Err(element_gone());
        }
        Ok(target)
    }

    /// Refuses a page of a website the agent may only read.
    fn operable(&self, url: &str) -> Result<(), NativeError> {
        if may_operate(
            url,
            &self.rights.sites,
            self.rights.all,
            &self.session.once_allowed_sites(),
        ) {
            Ok(())
        } else {
            Err(NativeError::new(
                "read_only_site",
                "The agent may only read this website, not operate it.",
            ))
        }
    }

    /// Asks what the approval table asks for `effect`; returns whether the user allowed a submit.
    /// That lets no request go yet: the caller arms the tab ([`Self::arm`]) once the page is known
    /// to still be the one that was asked about, right before its input.
    async fn approve(
        &self,
        tool: &str,
        effect: Effect,
        target: &Target,
        fields: Vec<BrowserField>,
    ) -> Result<bool, NativeError> {
        let kind = match need(self.mode, effect) {
            Need::Run => return Ok(false),
            Need::Refuse(code) => {
                return Err(NativeError::new(
                    code,
                    "The approval mode of this agent only lets reading actions run.",
                ))
            }
            Need::Ask(kind) => kind,
        };
        let question = BrowserQuestion {
            kind,
            agent: String::new(),
            site: Some(site_of(&target.url)),
            tool: Some(tool.to_owned()),
            label: Some(target.name.clone()),
            fields,
            reason: None,
            bytes: None,
            entries: Vec::new(),
            profile: None,
            mapping: Vec::new(),
            grants_site: false,
        };
        self.tools.ask(self.session, question, self.cancel).await?;
        Ok(kind == BrowserPromptKind::Submit)
    }

    /// Lets the next changing request of `tab` go when the user allowed a submit (`submits`).
    fn arm(&self, tab: &Tab, submits: bool) {
        if submits {
            self.session.arm(&tab.id);
        }
    }

    /// The element to act on once a question asked at `asked` was answered: `before`, or, after
    /// one that took the user a while, what `again` finds now, which must be the same element.
    async fn still(
        &self,
        asked: Instant,
        before: Target,
        again: impl Future<Output = Result<Target, NativeError>>,
    ) -> Result<Target, NativeError> {
        if asked.elapsed() < THOUGHT {
            return Ok(before);
        }
        match again.await {
            Ok(now) if now.same(&before) => Ok(now),
            outcome => Err(outcome.err().unwrap_or_else(view_changed)),
        }
    }

    /// Waits until the page settled and the questions the action set off are answered, then
    /// reads the page.
    /// An error once the call ended: input still in flight must not be followed by more.
    pub(super) fn still_running(&self) -> Result<(), NativeError> {
        if self.cancel.is_cancelled() {
            self.session.disarm();
            return Err(NativeError::new(
                "cancelled",
                "The call ended before this step.",
            ));
        }
        Ok(())
    }

    async fn finish(
        &self,
        tab: &Tab,
        events: tokio::sync::mpsc::UnboundedReceiver<Event>,
    ) -> Result<NativeReply, NativeError> {
        let session = Arc::clone(self.session);
        let settled = tab.settle(events, &move || session.questions_open()).await;
        while self.session.questions_open() && !self.cancel.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        self.session.disarm();
        settled.map_err(tab_error)?;
        Ok(json!({ "tab": tab.id }).into())
    }

    /// `browser.click`: a real click in the middle of the element.
    async fn click(&self, tab: &Tab, element: u32) -> Result<NativeReply, NativeError> {
        let target = self.target(tab, json!({ "target": element })).await?;
        self.operable(&target.url)?;
        // The click would land in the document inside, whose website the rights of this page do
        // not cover; its own elements are listed on their own.
        if target.frame {
            return Err(NativeError::invalid_input(
                Some("element"),
                "a frame: click an element inside it",
            ));
        }
        let (effect, fields) = click_effect(&target);
        let asked = Instant::now();
        let submits = self
            .approve("browser.click", effect, &target, fields)
            .await?;
        let target = self
            .still(
                asked,
                target,
                self.target(tab, json!({ "target": element })),
            )
            .await?;
        self.arm(tab, submits);
        tab.take_refusal();
        let events = tab.events();
        let clicked = self
            .session
            .own(input::click(
                self.connection,
                &tab.session,
                target.x,
                target.y,
            ))
            .await;
        if clicked.is_err() {
            // The approval armed this tab; a failed CDP input must not leave that one-request
            // allowance available to a later page request.
            self.session.disarm();
        }
        clicked.map_err(browser_error)?;
        self.finish(tab, events).await
    }
}
