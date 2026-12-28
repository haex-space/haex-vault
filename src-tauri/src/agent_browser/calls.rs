//! The parts of a browser tool call (spec 065, contracts/browser-tools.md): the inputs, the errors
//! an agent sees, and the steps on a tab that several tools share.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use super::cdp::Connection;
use super::challenge;
use super::consent;
use super::error::BrowserError;
use super::frames::{self, FrameAccess};
use super::read::{self, page_result};
use super::session::{Session, Tabs};
use super::sites::Site;
use super::tab::{PageInfo, Tab, TabError, LOAD_TIMEOUT};
use crate::chat::tools::native_action::{NativeError, NativeReply};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Open {
    pub(super) url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OnTab {
    pub(super) tab: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReadPage {
    pub(super) tab: String,
    #[serde(default)]
    pub(super) from: usize,
    pub(super) section: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Navigate {
    pub(super) tab: String,
    pub(super) to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scroll {
    pub(super) tab: String,
    pub(super) direction: Option<String>,
    pub(super) amount: Option<Amount>,
    pub(super) element: Option<u32>,
}

/// How far `browser.scroll` turns the wheel: a page (most of the view), or pixels.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Amount {
    Page(String),
    Pixels(f64),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PressKey {
    pub(super) tab: String,
    pub(super) key: String,
    #[serde(default)]
    pub(super) modifiers: Vec<super::keys::Modifier>,
    pub(super) element: Option<u32>,
    pub(super) count: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FollowLink {
    pub(super) tab: String,
    pub(super) element: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Wait {
    pub(super) tab: String,
    #[serde(rename = "for")]
    pub(super) until: String,
    pub(super) text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Click {
    pub(super) tab: String,
    pub(super) element: u32,
}

/// A point of the full screenshot, in image pixels (FR-058).
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Point {
    pub(super) x: f64,
    pub(super) y: f64,
}

/// `browser.hover`: the middle of an element, or a point of the screenshot.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hover {
    pub(super) tab: String,
    pub(super) element: Option<u32>,
    pub(super) x: Option<f64>,
    pub(super) y: Option<f64>,
}

/// `browser.click_at`: a click at a point of the screenshot.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ClickAt {
    pub(super) tab: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) button: Option<String>,
    pub(super) count: Option<u8>,
}

/// `browser.drag`: from one point of the screenshot to another.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Drag {
    pub(super) tab: String,
    pub(super) from: Point,
    pub(super) to: Point,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TypeText {
    pub(super) tab: String,
    pub(super) element: u32,
    pub(super) text: String,
    #[serde(default)]
    pub(super) submit: bool,
    /// `text` (the default) inserts the text; `keys` presses one key per character (FR-050).
    pub(super) mode: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Select {
    pub(super) tab: String,
    pub(super) element: u32,
    pub(super) value: String,
}

/// `browser.media`: what to do to a player on the page (FR-054).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Media {
    pub(super) tab: String,
    pub(super) element: u32,
    pub(super) action: String,
    /// Where `seek` goes, in seconds.
    pub(super) to: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FillLogin {
    pub(super) tab: String,
    pub(super) form: Option<u32>,
}

/// `browser.entry.fill`: the form and the agent's purpose, shown to the user as its statement.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EntryFill {
    pub(super) tab: String,
    pub(super) form: Option<u32>,
    pub(super) purpose: String,
}

/// `browser.credentials.create`: the new password field and the username the agent chose.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewLogin {
    pub(super) tab: String,
    pub(super) element: u32,
    pub(super) username: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Upload {
    pub(super) tab: String,
    pub(super) element: u32,
    pub(super) path: String,
}

pub(super) fn input<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, NativeError> {
    serde_json::from_value(value)
        .map_err(|error| NativeError::invalid_input(None, error.to_string()))
}

pub(super) fn not_allowed() -> NativeError {
    NativeError::new("not_allowed", "The browser is not allowed for this agent.")
}

pub(super) fn stopped() -> NativeError {
    NativeError::new(
        "stopped",
        "The user stopped this browser session. Do not continue in the browser unless the user \
         asks again.",
    )
}

pub(super) fn paused() -> NativeError {
    NativeError::new(
        "paused",
        "The user is operating the browser right now. Wait and try again later; nothing of the \
         user's own actions is reported to you.",
    )
}

pub(super) fn browser_error(error: BrowserError) -> NativeError {
    match error {
        BrowserError::Protocol(message) if message == "element_gone" => NativeError::new(
            "element_gone",
            "This element number no longer exists; read the page again.",
        ),
        other => NativeError::new(other.code(), other.to_string()),
    }
}

pub(super) fn tab_error(error: TabError) -> NativeError {
    match error {
        TabError::Refused("blocked_address") => NativeError::new(
            "blocked_address",
            "This address can never be opened by an agent.",
        ),
        TabError::Refused("blocked_by_filter") => NativeError::new(
            "blocked_by_filter",
            "A filter list blocks this page, as an ad blocker would; the user can switch the list off in the settings.",
        ),
        TabError::Refused("user_declined") => NativeError::new(
            "user_declined",
            "The user declined to send this to the website.",
        ),
        TabError::Refused("no_answer") => NativeError::new(
            "no_answer",
            "The user did not answer in time; nothing was sent.",
        ),
        TabError::Refused("plan_mode") => NativeError::new(
            "plan_mode",
            "The approval mode of this agent lets nothing be sent to a website.",
        ),
        TabError::Refused("site_blocked") => NativeError::new(
            "site_blocked",
            "The user blocked this website for this agent.",
        ),
        TabError::Refused("stopped") => stopped(),
        TabError::Refused("file_chooser") => NativeError::new(
            "file_chooser",
            "This opens a file chooser, which an agent cannot use. Put the file in with \
             browser.upload.",
        ),
        TabError::Refused(_) => NativeError::new(
            "site_not_allowed",
            "This website is not allowed for this agent.",
        ),
        TabError::Timeout => {
            NativeError::new("page_timeout", "The page did not load within 30 seconds.")
        }
        TabError::Browser(error) => browser_error(error),
    }
}

pub(super) fn unknown_tab(tab: &str) -> NativeError {
    NativeError::invalid_input(Some("tab"), format!("no agent tab {tab}"))
}

/// The website of `url` as text; empty for `about:blank`.
pub(super) fn site_of(url: &str) -> String {
    Site::parse(url)
        .map(|site| site.to_string())
        .unwrap_or_default()
}

/// Opens a new tab in `tabs`, at most [`super::session::MAX_TABS`].
pub(super) async fn new_tab(
    connection: &Arc<Connection>,
    session: &Arc<Session>,
    tabs: &mut Tabs,
) -> Result<String, NativeError> {
    let Some(id) = session.reserve_new_tab(None) else {
        return Err(NativeError::new(
            "too_many_tabs",
            "An agent has at most 5 tabs; close one first.",
        ));
    };
    let opened = Tab::open(
        connection,
        id.clone(),
        session.guard(id.clone()),
        session.tab_hooks(&id).await,
    )
    .await;
    let tab = match opened {
        Ok(tab) => tab,
        Err(error) => {
            session.forget_targets(&id);
            return Err(browser_error(error));
        }
    };
    tabs.open.push(tab);
    Ok(id)
}

/// The page result of `tab`: its own elements and, unless a `section` is asked for, those of its
/// frames the agent may operate (FR-053).
pub(super) async fn read_tab(
    connection: &Connection,
    tab: &Tab,
    from: usize,
    section: Option<u32>,
    access: &FrameAccess<'_>,
) -> Result<NativeReply, NativeError> {
    // A banner of cookies is declined before the page is read, so the agent does not read it.
    consent::settle(connection, tab).await;
    let mut raw = read::raw(connection, &tab.session, section)
        .await
        .map_err(browser_error)?;
    if raw.gone {
        return Err(browser_error(BrowserError::Protocol(
            "element_gone".to_owned(),
        )));
    }
    let mut not_operable = Vec::new();
    let mut challenge = challenge::of_page(&raw.title);
    if section.is_none() {
        let found = frames::read(connection, tab, access, raw.total as u32, false).await;
        raw.elements.extend(found.elements);
        tab.set_frames(found.slices);
        not_operable = found.not_operable;
        challenge = challenge.or(found.challenge);
        raw.scan_limit |= found.scan_limit;
    } else {
        tab.set_frames(Vec::new());
    }
    let site = site_of(&raw.url);
    tab.set_page(PageInfo {
        site: site.clone(),
        title: raw.title.clone(),
    });
    let mut result = page_result(&tab.id, &site, raw, from);
    if !not_operable.is_empty() {
        result["untrusted_page_content"]["frames_not_operable"] = serde_json::json!(not_operable);
    }
    // One of a few fixed words, whatever the page says (FR-067).
    if let Some(kind) = challenge {
        result["untrusted_page_content"]["challenge"] = serde_json::json!(kind);
    }
    Ok(NativeReply {
        result,
        images: Vec::new(),
        target: Some(site),
    })
}

/// Waits up to [`LOAD_TIMEOUT`] until the page shows `wanted`.
pub(super) async fn wait_for_text(tab: &Tab, wanted: &str) -> Result<(), NativeError> {
    let found = tokio::time::timeout(LOAD_TIMEOUT, async {
        loop {
            if tab.text().await.is_ok_and(|text| text.contains(wanted)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    })
    .await;
    found
        .map_err(|_| NativeError::new("page_timeout", "The text did not appear within 30 seconds."))
}

/// Waits up to [`LOAD_TIMEOUT`] until the main document is complete.
pub(super) async fn wait_for_load(tab: &Tab) -> Result<(), NativeError> {
    let loaded = tokio::time::timeout(LOAD_TIMEOUT, async {
        loop {
            if tab.ready().await.unwrap_or(false) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    })
    .await;
    loaded.map_err(|_| {
        NativeError::new(
            "page_timeout",
            "The page did not finish loading within 30 seconds.",
        )
    })?;
    Ok(())
}
