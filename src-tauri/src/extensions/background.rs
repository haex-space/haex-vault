//! What an extension has running that nobody is looking at (spec 110 FR-030, FR-031, research
//! R15): its shells, file watches, peer lobbies, mail watches and model jobs, listed from the
//! registries that own them, and the event that tells haex-vault's window when the set changes.
//!
//! A registry stays the one owner of its items. It lists them (`activity`) and calls its
//! [`Changed`] notifier after every start and end; nothing here keeps a second copy.

use std::sync::{Arc, OnceLock, Weak};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ts_rs::TS;
use uuid::Uuid;

use super::bridge::dispatch::Emit;
use super::host::ExtensionHost;

/// Tells haex-vault's window which activity an extension has: `{extensionId, hasBackend, items}`.
pub const BACKGROUND_ACTIVITY: &str = "extension-background-activity";

/// The kinds of activity an extension can leave running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum ActivityKind {
    Shell,
    FileWatch,
    PeerLobby,
    MailWatch,
    ModelJob,
}

/// One running item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct Activity {
    #[ts(inline)]
    pub kind: ActivityKind,
    /// The item's key in its registry: a session id, a rule id, a lobby id, `account/mailbox`, a job id.
    pub id: String,
    /// Milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub started_at: i64,
    /// Whether the user may keep it running when its last frame closes. A file watch only a
    /// frame's chooser allowed ends with that frame, and a model job always does.
    pub keepable: bool,
}

/// What a registry calls after it started or ended an item of an extension. Set once, at setup;
/// until then it does nothing. A registry calls it with none of its own locks held, because the
/// listener reads the registry again.
#[derive(Clone, Default)]
pub struct Changed(Arc<OnceLock<Listener>>);

type Listener = Arc<dyn Fn(Uuid) + Send + Sync>;

impl Changed {
    pub fn set(&self, listener: Listener) {
        let _ = self.0.set(listener);
    }

    pub fn notify(&self, extension_id: Uuid) {
        if let Some(listener) = self.0.get() {
            listener(extension_id);
        }
    }
}

impl ExtensionHost {
    /// Everything `extension_id` has running that a closed frame does not end by itself or that
    /// the user may keep, oldest first.
    pub fn background_activity(&self, extension_id: Uuid) -> Vec<Activity> {
        let mut items: Vec<Activity> = self
            .all_background_activity()
            .into_iter()
            .filter(|(owner, _)| *owner == extension_id)
            .map(|(_, activity)| activity)
            .collect();
        items.sort_by(|a, b| (a.started_at, a.kind, &a.id).cmp(&(b.started_at, b.kind, &b.id)));
        items
    }

    /// The extensions that have such activity, with or without a frame.
    pub fn extensions_with_activity(&self) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = self
            .all_background_activity()
            .into_iter()
            .map(|(owner, _)| owner)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn all_background_activity(&self) -> Vec<(Uuid, Activity)> {
        let mut all = self.shells.activity();
        all.extend(self.fs.watches.activity());
        all.extend(self.peers.lobby_activity());
        all.extend(self.mail_watches.activity());
        all.extend(self.model_jobs.activity());
        all
    }

    /// Ends the items of `extension_id` that match: one (`kind` and `id`), all of a kind, or all.
    /// Each goes through the registry that owns it; a model job's end also reaches the frames through
    /// `emitter`. Ending what is gone is no error.
    pub fn end_background(
        &self,
        emitter: &dyn Emit,
        extension_id: Uuid,
        kind: Option<ActivityKind>,
        id: Option<&str>,
    ) {
        for item in self.background_activity(extension_id) {
            if kind.is_some_and(|k| k != item.kind) || id.is_some_and(|i| i != item.id) {
                continue;
            }
            match item.kind {
                ActivityKind::Shell => {
                    self.shells.end_one(extension_id, &item.id);
                }
                ActivityKind::FileWatch => {
                    self.fs.watches.stop(extension_id, &item.id);
                }
                ActivityKind::PeerLobby => {
                    super::peers::lobby::close(&self.peers, extension_id, &item.id)
                }
                ActivityKind::MailWatch => {
                    self.mail_watches.end_item(extension_id, &item.id);
                }
                ActivityKind::ModelJob => {
                    if let Ok(job) = item.id.parse() {
                        crate::model_jobs::bridge::cancel_announced(
                            emitter,
                            self,
                            extension_id,
                            job,
                        );
                    }
                }
            }
        }
    }

    /// Whether the bundle `extension_id` runs on this device declares a backend.
    pub fn has_backend(&self, extension_id: Uuid) -> bool {
        self.effective_bundle_id(extension_id)
            .and_then(|bundle| self.started(bundle))
            .is_some_and(|started| started.has_backend)
    }

    /// The event for `extension_id`: its items now and whether the question at a frame's close
    /// applies to it.
    fn background_payload(&self, extension_id: Uuid) -> Value {
        json!({
            "extensionId": extension_id.to_string(),
            "hasBackend": self.has_backend(extension_id),
            "items": self.background_activity(extension_id),
        })
    }

    /// Makes every registry tell `emitter` (haex-vault's window) when the activity of an
    /// extension changes. The listeners hold the host weakly, so wiring does not keep it alive.
    pub fn wire_background_events(self: &Arc<Self>, emitter: Arc<dyn Emit>) {
        let host: Weak<Self> = Arc::downgrade(self);
        let listener: Arc<dyn Fn(Uuid) + Send + Sync> = Arc::new(move |extension_id| {
            if let Some(host) = host.upgrade() {
                emitter.emit(BACKGROUND_ACTIVITY, host.background_payload(extension_id));
            }
        });
        self.shells.changed.set(Arc::clone(&listener));
        self.fs.watches.changed.set(Arc::clone(&listener));
        self.peers.lobbies_changed.set(Arc::clone(&listener));
        self.mail_watches.changed.set(Arc::clone(&listener));
        self.model_jobs.changed.set(listener);
    }
}
