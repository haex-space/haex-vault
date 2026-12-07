//! Navigating a tab and waiting for what an action sets off: settling, loading, history steps and refused documents.

use super::super::cdp::{page, runtime, Event};
use super::super::error::{BrowserError, Result};
use super::{Tab, TabError, LOAD_TIMEOUT, SETTLE};
use std::sync::PoisonError;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

impl Tab {
    /// Waits for what an action set off: a new document of the tab is waited for until it has
    /// loaded; otherwise the page gets [`SETTLE`]. A request refused meanwhile ends with its code.
    /// While `busy` (a question about what the page sends is open), loading has no time limit.
    pub async fn settle(
        &self,
        mut events: UnboundedReceiver<Event>,
        busy: &(dyn Fn() -> bool + Send + Sync),
    ) -> std::result::Result<(), TabError> {
        let main = self.target.as_str();
        let loading = tokio::time::timeout(SETTLE, async {
            while let Some(event) = events.recv().await {
                if event.method == "Page.frameStartedLoading" && event.params["frameId"] == main {
                    return true;
                }
            }
            false
        })
        .await
        .unwrap_or(false);
        let mut deadline = tokio::time::Instant::now() + LOAD_TIMEOUT;
        while loading && !self.refusal_pending() {
            match tokio::time::timeout(Duration::from_millis(200), events.recv()).await {
                Ok(Some(event)) if event.method == "Page.loadEventFired" => break,
                Ok(Some(_)) => {}
                Ok(None) => {
                    return Err(TabError::Browser(BrowserError::Unavailable(
                        "the browser ended".to_owned(),
                    )))
                }
                Err(_) if busy() => deadline = tokio::time::Instant::now() + LOAD_TIMEOUT,
                Err(_) if tokio::time::Instant::now() >= deadline => return Err(TabError::Timeout),
                Err(_) => {}
            }
        }
        match self.take_refusal() {
            Some(code) => Err(TabError::Refused(code)),
            None => Ok(()),
        }
    }

    pub(super) fn refusal_pending(&self) -> bool {
        self.refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Takes the code of the last refused document, if any.
    pub fn take_refusal(&self) -> Option<&'static str> {
        self.refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Loads `url` and waits until it has loaded. A document the guard refused ends with its code.
    pub async fn go(&self, url: &str) -> std::result::Result<(), TabError> {
        self.take_refusal();
        let mut events = self.connection.subscribe(Some(&self.session));
        let has_loader = match page::navigate(&self.connection, &self.session, url).await {
            Ok(has_loader) => has_loader,
            Err(error) => return Err(self.refusal_or(error)),
        };
        if has_loader {
            self.wait_for_load(&mut events).await
        } else if let Some(code) = self.take_refusal() {
            Err(TabError::Refused(code))
        } else {
            Ok(())
        }
    }

    /// Whether the main document has finished loading.
    pub async fn ready(&self) -> Result<bool> {
        let (frame, _) = page::main_frame(&self.connection, &self.session).await?;
        let context = page::isolated_world(&self.connection, &self.session, &frame).await?;
        let ready = runtime::evaluate(
            &self.connection,
            &self.session,
            context,
            "document.readyState === 'complete'",
        )
        .await?;
        Ok(ready.as_bool().unwrap_or(false))
    }

    /// Goes back or forward in the tab's history; nothing there is no error.
    pub async fn step(&self, back: bool) -> std::result::Result<(), TabError> {
        let (current, entries) = page::history(&self.connection, &self.session).await?;
        let next = if back {
            current.checked_sub(1)
        } else {
            Some(current + 1)
        };
        let Some(&entry) = next.and_then(|index| entries.get(index)) else {
            return Ok(());
        };
        self.take_refusal();
        let mut events = self.connection.subscribe(Some(&self.session));
        page::go_to_entry(&self.connection, &self.session, entry).await?;
        self.wait_for_load(&mut events).await
    }

    /// Loads the page again.
    pub async fn reload(&self) -> std::result::Result<(), TabError> {
        self.take_refusal();
        let mut events = self.connection.subscribe(Some(&self.session));
        page::reload(&self.connection, &self.session).await?;
        self.wait_for_load(&mut events).await
    }

    pub(super) async fn wait_for_load(
        &self,
        events: &mut UnboundedReceiver<Event>,
    ) -> std::result::Result<(), TabError> {
        let loaded = tokio::time::timeout(LOAD_TIMEOUT, async {
            while let Some(event) = events.recv().await {
                if event.method == "Page.loadEventFired" {
                    return true;
                }
            }
            false
        })
        .await;
        if let Some(code) = self.take_refusal() {
            return Err(TabError::Refused(code));
        }
        match loaded {
            Ok(true) => Ok(()),
            Ok(false) => Err(TabError::Browser(BrowserError::Unavailable(
                "the browser ended".to_owned(),
            ))),
            Err(_) => Err(TabError::Timeout),
        }
    }

    pub(super) fn refusal_or(&self, error: BrowserError) -> TabError {
        match self.take_refusal() {
            Some(code) => TabError::Refused(code),
            None => TabError::Browser(error),
        }
    }
}
