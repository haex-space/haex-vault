//! The in-memory state of the extension host for the one vault of this process (ADR-0003): open
//! frame sessions and the started bundles the protocol handler serves. It ends with the process.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use uuid::Uuid;

use super::backend::gate::ChangeMode;
use super::bridge::frames::FrameRegistry;
use super::notifications::{NotificationSpec, NotificationState, Respond, ShownNotification};
use super::permissions::prompts::PermissionState;
use super::registry::start::Started;
use crate::locks::lock_or_recover;
use crate::model_jobs::delegate::{DatabaseOfOpenVault, ToolsOfOpenVault};
use crate::model_jobs::local_slot::LocalSlot;
use crate::model_jobs::model_source::{ModelSource, Providers};
use crate::vault_gate::ChildRegistry;

/// What haex-vault's window reports about itself for `extension_context_get`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostContext {
    /// `light`, `dark` or `system`, as the SDK's `ApplicationContext` names them.
    pub theme: &'static str,
    pub locale: String,
    /// The colour token values for the scheme shown (spec 108): variable name with `--` to a CSS
    /// colour, sanitised by `sanitize_tokens`. A sorted map, so equality and JSON are stable.
    pub tokens: BTreeMap<String, String>,
}

impl Default for HostContext {
    fn default() -> Self {
        Self {
            theme: "system",
            locale: "de".to_owned(),
            tokens: BTreeMap::new(),
        }
    }
}

/// Entries of a token map a frame may receive (spec 108, research R5).
const MAX_TOKENS: usize = 64;
const MAX_TOKEN_NAME: usize = 48;
const MAX_TOKEN_VALUE: usize = 120;

/// Keeps the entries that have the shape of a colour token: a name `--` plus 1 to 48 of
/// `[a-z0-9-]` starting with a letter or digit, a value of 1 to 120 characters from
/// `[A-Za-z0-9 .,%/()#+-]`, at most 64 entries (the first by name). The caller is haex-vault's own
/// window; this only keeps a stray value from reaching every frame and bounds the size.
fn sanitize_tokens(tokens: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let name_ok = |key: &str| {
        key.strip_prefix("--").is_some_and(|name| {
            (1..=MAX_TOKEN_NAME).contains(&name.len())
                && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
    };
    let value_ok = |value: &str| {
        (1..=MAX_TOKEN_VALUE).contains(&value.len())
            && value.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || matches!(c, ' ' | '.' | ',' | '%' | '/' | '(' | ')' | '#' | '+' | '-')
            })
    };
    tokens
        .iter()
        .filter(|(key, value)| name_ok(key) && value_ok(value))
        .take(MAX_TOKENS)
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// What haex-vault does outside its window for extensions (US8): the app sets it once at start; tests
/// set a recording one. Without it these functions are not available (8001).
pub trait Desktop: Send + Sync {
    /// Opens an address in the system's browser.
    fn open_url(&self, url: &str) -> Result<(), String>;

    /// Shows a system notification; `respond` hears what the user did with it, if the system
    /// reports it.
    fn show_notification(
        &self,
        _notification: &NotificationSpec,
        _respond: Respond,
    ) -> Result<Box<dyn ShownNotification>, String> {
        Err("notifications are not available".to_owned())
    }

    /// Whether the system lets haex-vault show notifications; asks the person the first time where the
    /// system wants that (Android's `POST_NOTIFICATIONS`, spec 043 FR-023). Blocking: the bridge
    /// calls it on a worker thread.
    fn notifications_allowed(&self) -> bool {
        true
    }
}

#[derive(Default)]
pub struct ExtensionHost {
    pub frames: FrameRegistry,
    /// The model jobs running for extension frames; credentials and provider state stay in the
    /// host and are never part of a frame session.
    pub(crate) model_jobs: crate::model_jobs::JobRegistry,
    /// The questions to the user which model takes a step whose model failed (spec 055).
    pub replacements: crate::model_jobs::replacement::ModelReplacements,
    /// Frames the agent's tool calls wait for (spec 018, research R9).
    pub agent_frames: super::agent_tools::frame_request::FrameRequests,
    /// Dialog choices per frame, haex-vault's protected places and folder watches (US9).
    pub fs: super::fs::FsState,
    /// Open permission questions and decisions held in memory (US3).
    pub permissions: PermissionState,
    /// System notifications shown for extensions (US8).
    pub notifications: NotificationState,
    /// Mailboxes extensions watch for new messages (US11).
    pub mail_watches: super::mail::watch::MailWatches,
    /// Shells started by extensions (US11).
    pub shells: super::shell::ShellState,
    /// WebSocket connections opened by extensions (spec 123).
    pub sockets: super::sockets::SocketState,
    /// Provider and dialogs of the remote storage of extensions (spec 038).
    pub storage: super::remote_storage_dialog::StorageState,
    /// Opened encrypted folders and the open folder choosers of extensions (spec 048 US6).
    pub encrypted: super::encrypted_folder_choose::EncryptedFolderState,
    /// Channels to the same extension on devices of other vaults (spec 057).
    pub peers: super::peers::PeerState,
    /// The links people handed to extensions, until the extension takes them (spec 063).
    pub openers: crate::openers::requests::OpenRequests,
    /// Entry and Content-Security-Policy per bundle started in this process.
    started: Mutex<HashMap<Uuid, Arc<Started>>>,
    /// The bundle each extension last started with on this device, to see an update.
    effective: Mutex<HashMap<Uuid, Uuid>>,
    context: Mutex<HostContext>,
    /// Open confirmation dialogs by request id: the frame that asked and where the answer goes.
    dialogs: Mutex<HashMap<String, (String, Sender<bool>)>>,
    /// Folder dialogs that wait for the person (spec 131).
    pub folder_requests: super::fs::folder_requests::FolderRequests,
    /// Running SQL calls per extension (limit `max_concurrent`).
    running_sql: Arc<Mutex<HashMap<Uuid, u64>>>,
    /// Developer mode is on for the open vault: haex-vault's document may frame development servers.
    dev_frames: AtomicBool,
    /// The document haex-vault's window shows was served with the development origins.
    served_dev_frames: AtomicBool,
    desktop: OnceLock<Arc<dyn Desktop>>,
    /// The origin of the media server, where frames read their big files (spec 109); set once at
    /// setup, before any frame starts, and part of every frame's policy.
    stream_origin: OnceLock<String>,
    /// Where model jobs get their adapters; haex-vault's providers unless a test sets a scripted one.
    model_source: OnceLock<Arc<dyn ModelSource>>,
    /// The vault's registry of child processes, for the agents of subscriptions that run model jobs.
    model_children: OnceLock<ChildRegistry>,
    /// Where model jobs borrow a local model from: the chat's place (spec 055 FR-033).
    model_local: OnceLock<Arc<dyn LocalSlot>>,
    /// Where the agent of a subscription that runs a model job finds the tools of the open vault
    /// (spec 094).
    model_tools: OnceLock<ToolsOfOpenVault>,
    /// Where that agent's refreshed credential is kept.
    model_database: OnceLock<DatabaseOfOpenVault>,
    /// The runtime of extension backends (spec 110). Not created before the first call that
    /// needs it: a vault without a backend runs no engine and no ticker thread (FR-022).
    backends: OnceLock<super::backend::runtime::BackendRuntime>,
    /// Ends, drains and holds back the backend calls of an extension while it is updated, disabled
    /// or removed (spec 110, research R8).
    pub backend_gate: super::backend::gate::Gate,
}

/// A running SQL call; dropping it frees its place.
pub struct SqlSlot {
    running: Arc<Mutex<HashMap<Uuid, u64>>>,
    extension_id: Uuid,
}

impl Drop for SqlSlot {
    fn drop(&mut self) {
        let mut running = lock_or_recover(&self.running);
        if let Some(count) = running.get_mut(&self.extension_id) {
            *count = count.saturating_sub(1);
        }
    }
}

impl ExtensionHost {
    /// The runtime of extension backends, created on first use.
    pub fn backends(&self) -> &super::backend::runtime::BackendRuntime {
        self.backends.get_or_init(|| {
            super::backend::runtime::BackendRuntime::new(
                super::backend::limits::QueueBounds::DEFAULT,
            )
        })
    }

    /// The runtime of extension backends if it has been created: a change of an extension that never
    /// ran a backend must not start one.
    pub fn backends_if_started(&self) -> Option<&super::backend::runtime::BackendRuntime> {
        self.backends.get()
    }

    /// Apply a change of `extension` (an update, a disable or a removal) with its backend calls
    /// ended and none starting, and drop the components its calls compiled (spec 110, research R8).
    /// A change of an extension that never ran a backend starts no runtime.
    pub fn backend_change<R>(&self, extension: Uuid, change: impl FnOnce() -> R) -> R {
        self.backend_change_with(extension, ChangeMode::End, change)
    }

    /// [`Self::backend_change`] with the mode the user chose (spec 110 FR-033): `Wait` lets the
    /// running calls finish before the change.
    pub fn backend_change_with<R>(
        &self,
        extension: Uuid,
        mode: ChangeMode,
        change: impl FnOnce() -> R,
    ) -> R {
        self.backend_change_with_id(extension, mode, None, change)
    }

    /// [`Self::backend_change_with`] with an operation id that owns any user escalation.
    pub fn backend_change_with_id<R>(
        &self,
        extension: Uuid,
        mode: ChangeMode,
        operation_id: Option<Uuid>,
        change: impl FnOnce() -> R,
    ) -> R {
        self.backend_gate
            .change_for(extension, mode, operation_id, || {
                let result = change();
                if let Some(runtime) = self.backends_if_started() {
                    runtime.forget_extension(extension);
                }
                result
            })
    }

    /// Ends what every extension with a frame or a backend call has running in this process: its
    /// file and mail watches, shells, channels and notifications. The vault's close calls it, so
    /// nothing a frame or a backend started waits for the process to end (spec 110, FR-027).
    pub fn end_all_running(&self) {
        let mut ids = self.frames.extension_ids();
        ids.extend(self.backend_gate.extensions());
        // What the user kept outlives its frame, so its extension may have none (spec 110 R15).
        ids.extend(self.extensions_with_activity());
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            super::registry::lifecycle::end_running(self, id);
        }
        self.sockets.end_all();
    }

    /// Whether [`ExtensionHost::backends`] has been called yet.
    pub fn backends_started(&self) -> bool {
        self.backends.get().is_some()
    }

    /// The in-memory registry of running model jobs.
    pub(crate) fn model_jobs(&self) -> crate::model_jobs::JobRegistry {
        self.model_jobs.clone()
    }

    /// Where model jobs get their adapters.
    pub(crate) fn model_source(&self) -> Arc<dyn ModelSource> {
        self.model_source
            .get_or_init(|| {
                Arc::new(
                    Providers::new(
                        self.model_children.get().cloned().unwrap_or_default(),
                        self.model_local.get().cloned(),
                        self.model_tools.get().cloned(),
                    )
                    .with_database(self.model_database.get().cloned()),
                )
            })
            .clone()
    }

    /// The vault's registry of child processes; set once, at start, so that closing the vault ends
    /// the agent of a running model job with its other children.
    pub fn set_model_children(&self, children: ChildRegistry) {
        let _ = self.model_children.set(children);
    }

    /// Sets where model jobs find the tools of the open vault; only the first call counts, and only
    /// before the first job asks for its source.
    pub(crate) fn set_model_tools(&self, tools: ToolsOfOpenVault) {
        let _ = self.model_tools.set(tools);
    }

    /// Sets where model jobs find the database of the open vault; only the first call counts.
    pub(crate) fn set_model_database(&self, database: DatabaseOfOpenVault) {
        let _ = self.model_database.set(database);
    }

    /// Sets where model jobs borrow a local model from; only the first call counts, and only before
    /// the first job asks for its source.
    #[cfg(feature = "llm-llamacpp")]
    pub(crate) fn set_model_local(&self, slot: Arc<dyn LocalSlot>) {
        let _ = self.model_local.set(slot);
    }

    /// Sets what haex-vault does on the desktop; only the first call counts.
    pub fn set_desktop(&self, desktop: Arc<dyn Desktop>) {
        let _ = self.desktop.set(desktop);
    }

    /// Sets the origin of the media server; only the first call counts.
    pub fn set_stream_origin(&self, origin: String) {
        let _ = self.stream_origin.set(origin);
    }

    /// The origin of the media server, if it runs; a frame's policy names exactly this.
    pub fn stream_origin(&self) -> Option<String> {
        self.stream_origin.get().cloned()
    }

    pub fn desktop(&self) -> Option<Arc<dyn Desktop>> {
        self.desktop.get().cloned()
    }

    fn started_map(&self) -> MutexGuard<'_, HashMap<Uuid, Arc<Started>>> {
        lock_or_recover(&self.started)
    }

    pub fn remember_started(&self, started: Started) -> Arc<Started> {
        let started = Arc::new(started);
        self.started_map()
            .insert(started.bundle_id, Arc::clone(&started));
        started
    }

    pub fn started(&self, bundle_id: Uuid) -> Option<Arc<Started>> {
        self.started_map().get(&bundle_id).cloned()
    }

    /// Records that `extension_id` now runs `bundle_id`; returns the bundle it ran before.
    pub fn note_effective(&self, extension_id: Uuid, bundle_id: Uuid) -> Option<Uuid> {
        lock_or_recover(&self.effective).insert(extension_id, bundle_id)
    }

    /// The bundle this process currently follows for the extension, if it has started one.
    pub fn effective_bundle_id(&self, extension_id: Uuid) -> Option<Uuid> {
        lock_or_recover(&self.effective).get(&extension_id).copied()
    }

    /// Forgets the bundle of a removed extension: its next start is not an update.
    pub fn forget_effective(&self, extension_id: Uuid) {
        lock_or_recover(&self.effective).remove(&extension_id);
    }

    /// Whether haex-vault's next document may frame development servers (`dev_csp`).
    pub fn dev_frames(&self) -> bool {
        self.dev_frames.load(Ordering::SeqCst)
    }

    pub fn set_dev_frames(&self, allowed: bool) {
        self.dev_frames.store(allowed, Ordering::SeqCst);
    }

    /// Whether the document haex-vault's window shows may frame development servers.
    pub fn served_dev_frames(&self) -> bool {
        self.served_dev_frames.load(Ordering::SeqCst)
    }

    pub fn note_served_dev_frames(&self, allowed: bool) {
        self.served_dev_frames.store(allowed, Ordering::SeqCst);
    }

    pub fn context(&self) -> HostContext {
        lock_or_recover(&self.context).clone()
    }

    /// Takes over the color scheme, language and colour token map haex-vault's window reports (a
    /// theme outside the SDK's names counts as `system`; the map is bounded by `sanitize_tokens`);
    /// returns whether any of them changed.
    pub fn set_context(
        &self,
        theme: &str,
        locale: &str,
        tokens: &BTreeMap<String, String>,
    ) -> bool {
        let theme = match theme {
            "light" => "light",
            "dark" => "dark",
            _ => "system",
        };
        let next = HostContext {
            theme,
            locale: locale.to_owned(),
            tokens: sanitize_tokens(tokens),
        };
        let mut current = lock_or_recover(&self.context);
        let changed = *current != next;
        *current = next;
        changed
    }

    fn dialogs(&self) -> MutexGuard<'_, HashMap<String, (String, Sender<bool>)>> {
        lock_or_recover(&self.dialogs)
    }

    /// Registers a dialog of `frame`; `false` while that frame already has one open.
    pub fn open_dialog(&self, request_id: &str, frame: &str, answer: Sender<bool>) -> bool {
        let mut dialogs = self.dialogs();
        if dialogs.values().any(|(f, _)| f == frame) {
            return false;
        }
        dialogs.insert(request_id.to_owned(), (frame.to_owned(), answer));
        true
    }

    /// Whether a confirmation or folder dialog of any frame of `extension_id` waits for the user.
    pub fn has_open_dialog(&self, extension_id: Uuid) -> bool {
        let frames: Vec<String> = self
            .frames
            .of_extension(extension_id)
            .iter()
            .map(|session| session.frame.clone())
            .collect();
        self.dialogs()
            .values()
            .any(|(frame, _)| frames.contains(frame))
            || self.folder_requests.waits_for(&frames)
    }

    /// Answers a dialog; an unknown or already answered one is ignored.
    /// `false` when no dialog with this id waits any more.
    pub fn resolve_dialog(&self, request_id: &str, confirmed: bool) -> bool {
        // Bound first: sending must not happen under the lock.
        let dialog = self.dialogs().remove(request_id);
        // The waiting call may have given up already.
        dialog.is_some_and(|(_, answer)| answer.send(confirmed).is_ok())
    }

    /// Ends the dialogs of a closed frame: their calls answer `false`.
    pub fn drop_dialogs_of(&self, frame: &str) {
        self.dialogs().retain(|_, (f, _)| f != frame);
        self.storage.drop_of(frame);
        self.encrypted.drop_of(frame);
        self.folder_requests.drop_of(frame);
    }

    /// A place for one more SQL call of `extension_id`, or `None` while `max` are running. Other
    /// extensions are not affected.
    pub fn enter_sql(&self, extension_id: Uuid, max: u64) -> Option<SqlSlot> {
        let mut running = lock_or_recover(&self.running_sql);
        let count = running.entry(extension_id).or_insert(0);
        if *count >= max {
            return None;
        }
        *count += 1;
        Some(SqlSlot {
            running: Arc::clone(&self.running_sql),
            extension_id,
        })
    }
}

#[cfg(test)]
#[path = "host_test_support.rs"]
mod test_support;
