//! The marker and hooks of a new tab of a session, and its counting of blocked requests.

use super::super::marker::{MarkerTexts, Signal};
use super::super::sessions::BrowserPause;
use super::super::sites::Site;
use super::super::tab::TabHooks;
use super::pause::Front;
use super::Session;
use crate::caller::Caller;
use crate::locks::lock_or_recover;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl Session {
    /// The next tab id, `t1`, `t2`, ….
    pub(super) fn next_tab_id(&self) -> String {
        format!("t{}", self.numbered.fetch_add(1, Ordering::SeqCst) + 1)
    }

    /// The marker of the new tab `tab` of this session, where the marker reports, and where the
    /// tab reports its targets.
    pub async fn tab_hooks(self: &Arc<Self>, tab: &str) -> TabHooks {
        let (session, tab) = (Arc::downgrade(self), tab.to_owned());
        let (signalled, stop) = (Arc::downgrade(self), Arc::clone(&self.hooks.stop));
        let asked = Arc::downgrade(self);
        let counting = Arc::downgrade(self);
        let dialogs = Arc::downgrade(self);
        let filter = self.env.filter().await;
        TabHooks {
            texts: MarkerTexts::new(
                &self.env.locale(),
                self.caller == Caller::BuiltinAgent,
                &self.agent_name().await,
            ),
            paused: Arc::new(move || asked.upgrade().is_some_and(|session| session.is_paused())),
            on_signal: Arc::new(move |signal| {
                if signal == Signal::Stop {
                    return stop();
                }
                if signal == Signal::Fullscreen {
                    // Set at once, not in the task below: the call that caused it may be about to
                    // read the flag, and a missing runtime must not lose it.
                    if let Some(session) = signalled.upgrade() {
                        session.fullscreen_refused.store(true, Ordering::Release);
                    }
                    return;
                }
                if matches!(
                    signal,
                    Signal::ConsentDeclined | Signal::ConsentOpen | Signal::ConsentWall
                ) {
                    // Set at once, like the fullscreen flag: the result of the call that read the
                    // banner away may be built before a spawned task runs.
                    if let Some(session) = signalled.upgrade() {
                        session.note_consent(signal);
                    }
                    return;
                }
                let (Some(session), Ok(runtime)) =
                    (signalled.upgrade(), tokio::runtime::Handle::try_current())
                else {
                    return;
                };
                runtime.spawn(async move {
                    match signal {
                        Signal::Takeover => {
                            session.take_over(BrowserPause::User, Front::Stay).await;
                        }
                        Signal::Return => {
                            session.give_back().await;
                        }
                        Signal::Input => session.noticed_input().await,
                        Signal::Stop
                        | Signal::Hello
                        | Signal::Fullscreen
                        | Signal::ConsentDeclined
                        | Signal::ConsentOpen
                        | Signal::ConsentWall => {}
                    }
                });
            }),
            on_target: Arc::new(move |target: &str| {
                if let Some(session) = session.upgrade() {
                    let mut targets = session.targets();
                    if targets.get(&None) == Some(&tab) {
                        targets.remove(&None);
                    }
                    targets.insert(Some(target.to_owned()), tab.clone());
                }
            }),
            filter,
            on_blocked: Arc::new(move |url: &str| {
                if let Some(session) = counting.upgrade() {
                    session.count_blocked(url);
                }
            }),
            on_document_blocked: None,
            on_dialog: Arc::new(move |params: &serde_json::Value| {
                if let Some(session) = dialogs.upgrade() {
                    session.note_dialog(params);
                }
            }),
            consent: self.env.reject_cookies().await,
        }
    }

    /// Counts a request the tracker filters blocked, by the website it went to; never its content.
    pub(super) fn count_blocked(&self, url: &str) {
        let site = Site::parse(url).map_or_else(|_| "other".to_owned(), |site| site.to_string());
        *lock_or_recover(&self.blocked).entry(site).or_default() += 1;
    }

    /// How many requests the tracker filters blocked in this session, per website.
    pub fn blocked(&self) -> BTreeMap<String, u32> {
        lock_or_recover(&self.blocked).clone()
    }
}
