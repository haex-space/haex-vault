//! Which tabs and targets a session holds in the run of a browser, and how they are noted, listed and forgotten.

use super::super::cdp::Connection;
use super::super::sessions::{BrowserLastAction, BrowserSessionView, BrowserTabView};
use super::{Session, Tabs, MAX_TABS};
use crate::caller::Caller;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError, Weak};

impl Session {
    pub(super) fn targets(&self) -> std::sync::MutexGuard<'_, BTreeMap<Option<String>, String>> {
        self.targets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The tab whose page or frame is the target `target`.
    pub(in super::super) fn tab_of_target(&self, target: &str) -> Option<String> {
        self.targets().get(&Some(target.to_owned())).cloned()
    }

    /// Reserves before any asynchronous opening: `Some` adopts a popup, `None` creates a target.
    pub(in super::super) fn reserve_new_tab(&self, target: Option<&str>) -> Option<String> {
        let mut targets = self.targets();
        let target = target.map(str::to_owned);
        if targets.contains_key(&target)
            || targets.values().collect::<BTreeSet<_>>().len() >= MAX_TABS
        {
            return None;
        }
        let tab = self.next_tab_id();
        targets.insert(target, tab.clone());
        Some(tab)
    }

    /// The targets tab `tab` reported: its page and its frames in their own process.
    pub(in super::super) fn targets_of(&self, tab: &str) -> Vec<String> {
        self.targets()
            .iter()
            .filter(|(_, owner)| owner.as_str() == tab)
            .filter_map(|(target, _)| target.clone())
            .collect()
    }

    /// Forgets the targets of tab `tab`, which left the session.
    pub fn forget_targets(&self, tab: &str) {
        self.targets().retain(|_, owner| owner != tab);
        self.tab_subjects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(tab);
    }

    /// What the sessions bar shows of this session.
    pub fn view(&self) -> BrowserSessionView {
        let shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        BrowserSessionView {
            id: self.id.clone(),
            agent: self.agent.get().cloned().unwrap_or_default(),
            builtin: self.caller == Caller::BuiltinAgent,
            tabs: shown.tabs.clone(),
            last_action: shown.last_action.clone(),
            paused: self.pause(),
        }
    }

    /// Notes the tabs after a call and, when `tool` is set, the call as the last action; the
    /// window hears of it.
    pub fn note(&self, tabs: &Tabs, tool: Option<(&str, String)>) {
        {
            let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
            shown.tabs = tabs
                .open
                .iter()
                .map(|tab| {
                    let page = tab.page();
                    BrowserTabView {
                        tab: tab.id.clone(),
                        site: page.site,
                        title: page.title,
                    }
                })
                .collect();
            if let Some((tool, site)) = tool {
                shown.last_action = Some(BrowserLastAction {
                    tool: tool.to_owned(),
                    site,
                    at: crate::passwords::clock::unix_millis(std::time::SystemTime::now()),
                });
            }
        }
        (self.hooks.changed)();
    }

    /// The tabs of this session in the run of `connection`; tabs of an earlier run are dropped.
    pub async fn tabs_of(
        self: &Arc<Self>,
        connection: &Arc<Connection>,
    ) -> tokio::sync::MutexGuard<'_, Tabs> {
        let mut tabs = self.tabs.lock().await;
        // An active tool-created tab holds this lock until its target is registered. A pending
        // reservation here therefore belongs to a cancelled call; popup reservations have targets.
        self.targets().remove(&None);
        if !Self::same_run(&tabs, connection) {
            tabs.open.clear();
            tabs.current = None;
            self.targets().clear();
            tabs.run = Some(Arc::downgrade(connection));
            self.watch_run(connection);
        }
        tabs
    }

    /// Follows the run of the browser the tabs belong to: a tab the user closes leaves the
    /// session, and when the browser ends (its window closed, a crash, the vault closing), the
    /// session ends with it.
    pub(super) fn watch_run(self: &Arc<Self>, connection: &Arc<Connection>) {
        let mut events = connection.subscribe(None);
        let (session, run) = (Arc::downgrade(self), Arc::downgrade(connection));
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                if event.method != "Target.detachedFromTarget" {
                    continue;
                }
                let (Some(gone), Some(session)) =
                    (event.params["sessionId"].as_str(), session.upgrade())
                else {
                    continue;
                };
                session.forget_tab(gone).await;
            }
            let Some(session) = session.upgrade() else {
                return;
            };
            let current = session
                .tabs
                .lock()
                .await
                .run
                .as_ref()
                .is_some_and(|known| known.ptr_eq(&run));
            if current {
                (session.hooks.gone)();
            }
        });
    }

    /// Whether `tabs` belong to the run of `connection`.
    pub(in super::super) fn same_run(tabs: &Tabs, connection: &Arc<Connection>) -> bool {
        tabs.run
            .as_ref()
            .and_then(Weak::upgrade)
            .is_some_and(|run| Arc::ptr_eq(&run, connection))
    }

    /// Drops the tab whose CDP session `gone` ended (the user closed it).
    pub(super) async fn forget_tab(&self, gone: &str) {
        let mut tabs = self.tabs.lock().await;
        let Some(index) = tabs.open.iter().position(|tab| tab.session == gone) else {
            return;
        };
        let tab = tabs.open.remove(index);
        if tabs.current.as_deref() == Some(tab.id.as_str()) {
            tabs.current = None;
        }
        self.forget_targets(&tab.id);
        self.note(&tabs, None);
    }
}
