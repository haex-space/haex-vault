//! The folder an extension asks for (spec 131, contracts/folder-request.md): haex-vault sends
//! [`FOLDER_REQUEST`] to its own window, which shows its folder dialog over the whole app, and the
//! call waits for the answer. The window can be operated by game controller, which the system's
//! folder dialog cannot.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use super::{protected, resolve, touches_denied, Reach};
use crate::extensions::bridge::blocking::recv_answer;
use crate::extensions::bridge::dispatch::Emit;
use crate::extensions::error::BridgeError;
use crate::extensions::host::ExtensionHost;
use crate::extensions::protocol::token;
use crate::locks::lock_or_recover;

/// Event to haex-vault's window: show the folder dialog.
pub const FOLDER_REQUEST: &str = "extension-folder-request";
/// Event to haex-vault's window: the request ended (answered, timed out or its frame closed).
pub const FOLDER_ENDED: &str = "extension-folder-ended";
/// A dialog nobody answers ends as a cancel, like a confirmation dialog.
pub const FOLDER_WAIT: Duration = Duration::from_secs(300);

/// Two cancels within this time end the questions of an extension for [`QUIET`].
const CANCEL_AGAIN: Duration = Duration::from_secs(10);
/// How long an extension then gets no dialog: the dialog covers the whole app, so an extension that
/// asks again at once would otherwise keep the person from closing it.
const QUIET: Duration = Duration::from_secs(30);

/// The cancels of one extension.
#[derive(Default)]
struct Patience {
    cancelled: Option<Instant>,
    quiet_until: Option<Instant>,
}

impl Patience {
    fn cancel(&mut self, now: Instant) {
        if self
            .cancelled
            .is_some_and(|at| now.duration_since(at) < CANCEL_AGAIN)
        {
            self.quiet_until = Some(now + QUIET);
        }
        self.cancelled = Some(now);
    }

    fn is_quiet(&self, now: Instant) -> bool {
        self.quiet_until.is_some_and(|until| now < until)
    }
}

/// What the extension does with the folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Purpose {
    #[default]
    Read,
    Save {
        count: usize,
    },
}

impl Purpose {
    /// Reading reaches everything below the folder; saved files are direct children of it.
    fn reach(self) -> Reach {
        match self {
            Self::Read => Reach::Tree,
            Self::Save { .. } => Reach::Path,
        }
    }
}

/// The frame that asks, and its extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asker {
    pub frame: String,
    pub extension_id: Uuid,
    /// The page of the frame that asked (`FrameSession::page`).
    pub page: u64,
}

struct Pending {
    frame: String,
    extension_id: Uuid,
    purpose: Purpose,
    answer: Sender<Option<PathBuf>>,
}

/// The folder dialogs that wait for the person, by request id.
#[derive(Default)]
pub struct FolderRequests {
    pending: Mutex<HashMap<String, Pending>>,
    patience: Mutex<HashMap<Uuid, Patience>>,
}

impl FolderRequests {
    fn pending(&self) -> MutexGuard<'_, HashMap<String, Pending>> {
        lock_or_recover(&self.pending)
    }

    /// Asks the window for a folder and waits for it. `None` on cancel, the frame's end, after
    /// `limit`, while the frame already has a request open, and without a dialog for a while after
    /// the person cancelled two in a row.
    ///
    /// `frame_open` is asked once the request can be dropped: a frame that closed before that
    /// gets no dialog, one that closes later is ended by [`Self::drop_of`].
    #[allow(clippy::too_many_arguments)]
    pub fn ask(
        &self,
        emitter: &dyn Emit,
        asker: Asker,
        purpose: Purpose,
        title: Option<&str>,
        start_path: Option<&str>,
        limit: Duration,
        frame_open: impl FnOnce() -> bool,
    ) -> Option<PathBuf> {
        let request_id = token::mint();
        let (sender, waiting) = mpsc::channel();
        {
            // The quiet check under this lock: a cancel that starts the quiet time holds it too.
            let mut pending = self.pending();
            let quiet = lock_or_recover(&self.patience)
                .get(&asker.extension_id)
                .is_some_and(|p| p.is_quiet(Instant::now()));
            if quiet || pending.values().any(|p| p.frame == asker.frame) {
                return None;
            }
            let entry = Pending {
                frame: asker.frame.clone(),
                extension_id: asker.extension_id,
                purpose,
                answer: sender,
            };
            pending.insert(request_id.clone(), entry);
        }
        if !frame_open() {
            self.pending().remove(&request_id);
            return None;
        }
        emitter.emit(
            FOLDER_REQUEST,
            json!({
                "requestId": request_id,
                "frame": asker.frame,
                "extensionId": asker.extension_id,
                "purpose": purpose,
                "title": title,
                "startPath": start_path,
            }),
        );
        let answer = recv_answer(&waiting, limit).flatten();
        self.pending().remove(&request_id);
        emitter.emit(
            FOLDER_ENDED,
            json!({ "requestId": request_id, "frame": asker.frame }),
        );
        answer
    }

    fn purpose_of(&self, request_id: &str) -> Option<Purpose> {
        self.pending().get(request_id).map(|p| p.purpose)
    }

    fn answer(&self, request_id: &str, path: Option<PathBuf>) {
        let mut pending = self.pending();
        let Some(answered) = pending.remove(request_id) else {
            return;
        };
        let mut patience = lock_or_recover(&self.patience);
        if path.is_some() {
            patience.remove(&answered.extension_id);
        } else {
            let now = Instant::now();
            let extension = patience.entry(answered.extension_id).or_default();
            extension.cancel(now);
            if extension.is_quiet(now) {
                // Dropping their senders ends the calls that wait with a dialog of their own.
                pending.retain(|_, p| p.extension_id != answered.extension_id);
            }
        }
        // The waiting call may have given up already.
        let _ = answered.answer.send(path);
    }

    /// Ends the requests of a closed frame: their calls are cancelled.
    pub fn drop_of(&self, frame: &str) {
        self.pending().retain(|_, p| p.frame != frame);
    }

    /// Whether a request of one of `frames` waits for the person.
    pub fn waits_for(&self, frames: &[String]) -> bool {
        self.pending().values().any(|p| frames.contains(&p.frame))
    }
}

/// The window's answer (`extension_folder_resolve`): `None` is cancel. A protected folder is an
/// error for the window and the request stays open, so the person chooses another or cancels. An
/// unknown or ended id is ignored.
pub fn resolve_choice(
    host: &ExtensionHost,
    request_id: &str,
    path: Option<&str>,
) -> Result<(), BridgeError> {
    let requests = &host.folder_requests;
    let Some(purpose) = requests.purpose_of(request_id) else {
        return Ok(());
    };
    let Some(path) = path else {
        requests.answer(request_id, None);
        return Ok(());
    };
    let environment = host.fs.environment()?;
    let path = resolve(path)?;
    if touches_denied(&environment, &path, purpose.reach()) {
        return Err(protected());
    }
    requests.answer(request_id, Some(path));
    Ok(())
}

#[cfg(test)]
#[path = "folder_requests_tests.rs"]
mod tests;
