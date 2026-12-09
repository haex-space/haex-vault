//! The message history's own session (spec 117 research R3): a token made at the unlock and
//! cleared at the close. The recorder sends every toast with it, and a toast with another token (one
//! queued while a vault closed) is dropped. It is not the diagnostic log's session, which is null
//! when the log folder cannot be attached: the toasts, among them the one about an unreadable log
//! (FR-014), are kept then too.
//!
//! While the session lasts, the kept toasts are pruned once at its start and then every hour, as
//! session work that ends with the close, so a vault that stays open and quiet does not keep a toast
//! past its 30 days (data-model "Bounds").

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Runtime};
use uuid::Uuid;

use super::store;
use crate::state::AppState;
use crate::vault_gate::{VaultDb, VaultGate};

/// Tells the interface the token of a new session, or `null` at the close.
pub const EVENT_SESSION: &str = "haex:message-history-session";
/// How often an open vault prunes its kept toasts.
pub const PRUNE_EVERY: Duration = Duration::from_secs(60 * 60);

/// Receives the token of a new session, and `None` when it ends.
pub type SessionEmitter = Arc<dyn Fn(Option<String>) + Send + Sync>;
/// Unix milliseconds, for the pruning (a test drives its own).
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

struct Current {
    token: String,
    device: Uuid,
    emit: SessionEmitter,
    timer: Option<tokio::task::AbortHandle>,
}

/// The session of the open vault, if one is open.
pub struct Sessions {
    current: Mutex<Option<Current>>,
}

/// The session of this process (one process holds one vault at a time).
pub static SESSIONS: Sessions = Sessions::new();

impl Default for Sessions {
    fn default() -> Self {
        Self::new()
    }
}

impl Sessions {
    pub const fn new() -> Self {
        Self {
            current: Mutex::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Current>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The token of the open session.
    pub fn token(&self) -> Option<String> {
        self.lock().as_ref().map(|current| current.token.clone())
    }

    /// The device of the open session.
    pub fn device(&self) -> Option<Uuid> {
        self.lock().as_ref().map(|current| current.device)
    }

    /// The device of the session `token` names, if it is the open one.
    pub fn device_for(&self, token: &str) -> Option<Uuid> {
        self.lock()
            .as_ref()
            .filter(|current| current.token == token)
            .map(|current| current.device)
    }

    /// Prunes once, makes the token, announces it and starts the hourly pruning. A session that was
    /// still open is ended first.
    pub(crate) async fn start(
        &self,
        db: &VaultDb,
        gate: &VaultGate,
        device: Uuid,
        clock: Clock,
        every: Duration,
        emit: SessionEmitter,
    ) -> String {
        self.end();
        prune(db, device, clock()).await;
        let timer = schedule_prune(db, gate, device, Arc::clone(&clock), every);
        let token = Uuid::new_v4().to_string();
        *self.lock() = Some(Current {
            token: token.clone(),
            device,
            emit: Arc::clone(&emit),
            timer,
        });
        emit(Some(token.clone()));
        token
    }

    /// Clears the token, stops the pruning and announces the end; nothing when no session is open.
    pub fn end(&self) {
        let Some(current) = self.lock().take() else {
            return;
        };
        if let Some(timer) = current.timer {
            timer.abort();
        }
        (current.emit)(None);
    }
}

/// Starts the session of the vault that was just unlocked. Never fails the unlock: without the
/// device of this installation no toast is kept.
pub async fn begin<R: Runtime>(app: &AppHandle<R>, state: &AppState) {
    let Ok(db) = state.database() else {
        return;
    };
    let device = match crate::storage::wm_session_commands::current_device_uuid(app, &db) {
        Ok(device) => device,
        Err(error) => {
            log::warn!("message history: no device, no toasts kept: {error}");
            return;
        }
    };
    let handle = app.clone();
    let emit: SessionEmitter = Arc::new(move |token| {
        let _ = handle.emit(EVENT_SESSION, token);
    });
    let clock: Clock = Arc::new(crate::diagnostic_log::now_ms);
    SESSIONS
        .start(&db, state.gate(), device, clock, PRUNE_EVERY, emit)
        .await;
}

/// Ends the session of the vault that closes.
pub fn end() {
    SESSIONS.end();
}

/// Deletes what is past the bounds; a failure waits for the next turn.
pub(crate) async fn prune(db: &VaultDb, device: Uuid, now: i64) {
    if let Err(error) = db.write(move |tx| store::prune(tx, device, now)).await {
        log::warn!("message history: could not prune the kept toasts: {error}");
    }
}

/// Prunes every `every` until the vault closes.
fn schedule_prune(
    db: &VaultDb,
    gate: &VaultGate,
    device: Uuid,
    clock: Clock,
    every: Duration,
) -> Option<tokio::task::AbortHandle> {
    let token = gate.token();
    let db = db.clone();
    let spawned = gate.spawn(async move {
        loop {
            tokio::select! {
                () = token.cancelled() => return,
                () = tokio::time::sleep(every) => {}
            }
            prune(&db, device, clock()).await;
        }
    });
    match spawned {
        Ok(handle) => Some(handle.abort_handle()),
        Err(error) => {
            log::warn!("message history: the pruning timer did not start: {error}");
            None
        }
    }
}
