//! `extension_frame_open`, `extension_frame_close`, `extension_frame_reloaded` and
//! `extension_bridge_call` (contracts/tauri-commands.md §Rahmen).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Runtime, State};
use ts_rs::TS;
use uuid::Uuid;

use crate::error::{HaexError, Result};
use crate::extensions::bridge::dispatch::{answer, call, CallContext, Emit};
use crate::extensions::bridge::events::emit_to_frames;
use crate::extensions::bridge::header::METHOD as HEADER_METHOD;
use crate::extensions::bridge::methods::context_of;
use crate::extensions::error::{BridgeError, ExtensionErrorCode};
use crate::extensions::host::ExtensionHost;
use crate::extensions::protocol::{encode_path, prefix};
use crate::extensions::registry::start::start;
use crate::passwords::clock::unix_millis;
use crate::state::AppState;
use crate::state_utils::active_database;
use crate::storage::wm_session_commands::current_device_uuid;

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub struct FrameOpened {
    /// Id of the frame session for bridge calls; never handed to the extension.
    pub frame: String,
    /// URL of the entry page with the start token, or of the development server.
    pub url: String,
    /// A development version (US12): its tab is marked, its console shown.
    pub dev: bool,
}

/// Starts the extension on this device if needed and opens a frame session for one tab.
#[tauri::command]
pub async fn extension_frame_open(
    app: AppHandle,
    state: State<'_, AppState>,
    extension_id: String,
    tab_id: String,
) -> Result<FrameOpened> {
    let extension_id = Uuid::parse_str(&extension_id).map_err(|_| HaexError::ExtensionNotFound)?;
    let db = active_database(&state)?;
    let device = current_device_uuid(&app, &db)?;
    let dev = db
        .read(move |q| {
            if crate::extensions::dev::registration(q, extension_id)?.is_none() {
                return Ok(None);
            }
            crate::extensions::dev::start(q, extension_id, device)
                .map(Some)
                .map_err(Into::into)
        })
        .await?;
    if let Some(registration) = dev {
        // The project as it reads now: a dev server that moved to another port is found.
        let project = tauri::async_runtime::spawn_blocking(move || {
            crate::extensions::dev::current_project(&registration)
        })
        .await
        .map_err(|e| HaexError::ExtensionNotReady {
            status: format!("start task: {e}"),
        })??;
        let session =
            state
                .extensions()
                .frames
                .open_dev(extension_id, &tab_id, Some(project.url.clone()));
        return Ok(FrameOpened {
            frame: session.frame.clone(),
            url: format!("{}/", project.url),
            dev: true,
        });
    }
    let stream_origin = state.extensions().stream_origin();
    let started = tauri::async_runtime::spawn_blocking(move || {
        start(
            &db,
            extension_id,
            device,
            unix_millis(std::time::SystemTime::now()),
            stream_origin.as_deref(),
        )
    })
    .await
    .map_err(|e| HaexError::ExtensionNotReady {
        status: format!("start task: {e}"),
    })??;
    let host = state.extensions();
    let started = host.remember_started(started);
    let session = host.frames.open(extension_id, started.bundle_id, &tab_id);
    Ok(FrameOpened {
        frame: session.frame.clone(),
        url: format!(
            "{}{}?hf={}",
            prefix(extension_id),
            encode_path(&started.entry),
            session.token
        ),
        dev: false,
    })
}

/// Ends a frame session. `keep` is the user's answer to the question asked when the last frame of
/// an extension with a backend closes (spec 110 FR-030): `true` leaves its keepable activity
/// running, `false` or none ends everything as before.
#[tauri::command]
pub async fn extension_frame_close(
    app: AppHandle,
    state: State<'_, AppState>,
    frame: String,
    keep: Option<bool>,
) -> Result<()> {
    close_frame(
        &state.extensions(),
        &WindowEmitter(app),
        &frame,
        keep.unwrap_or(false),
    );
    Ok(())
}

/// What closing `frame` ends. A job of the frame, a file watch only its chooser allowed, its
/// dialogs and its questions always end with it. What the extension has beyond the frame ends with
/// the last frame, except that `keep` leaves the shells, the watches the user's permission allows,
/// the mail watches and the lobbies running, and only when the extension has a backend. A frame
/// that is not the last, or an extension without a backend, ignores `keep`.
pub(crate) fn close_frame(host: &ExtensionHost, emitter: &dyn Emit, frame: &str, keep: bool) {
    if let Some(closed) = host.frames.close(frame) {
        host.peers.frame_closed(closed.extension_id, &closed.frame);
        host.permissions.frame_ended(closed.extension_id);
        host.model_jobs()
            .cancel_owned_by(&crate::model_jobs::JobOwner {
                extension_id: closed.extension_id,
                frame: closed.frame.clone(),
            });
        let last = host.frames.of_extension(closed.extension_id).is_empty();
        let keeping = keep && last && host.has_backend(closed.extension_id);
        host.fs
            .frame_closed(frame, closed.extension_id, last && !keeping);
        // A connection belongs to its frame: it ends with it, not only with the last one.
        host.sockets.end_frame(frame);
        if last {
            if keeping {
                host.peers.end_all_but_lobbies(closed.extension_id);
            } else {
                host.mail_watches.end_all(closed.extension_id);
                host.shells.end_all(closed.extension_id);
                host.peers.end_all(closed.extension_id);
            }
        }
    }
    host.drop_dialogs_of(frame);
    // Questions nobody waits for any more disappear from haex-vault's window.
    for request_id in host.permissions.frame_closed(frame) {
        emitter.emit(
            crate::extensions::bridge::permissions::PERMISSION_REQUEST_CANCELLED,
            serde_json::json!({ "requestId": request_id }),
        );
    }
}

/// A new page loaded in a frame and set up a new SDK channel: the shell output its old page had
/// not acknowledged is lost, so its shells no longer wait for it until it acknowledges again; held
/// answers about encrypted folders end (spec 048 FR-036).
#[tauri::command]
pub async fn extension_frame_reloaded(state: State<'_, AppState>, frame: String) -> Result<()> {
    reload_frame(&state.extensions(), &frame);
    Ok(())
}

/// What a reload does: it ends what only its old page could use, and never anything the user may
/// keep, so it asks nothing (spec 110 FR-030).
pub(crate) fn reload_frame(host: &ExtensionHost, frame: &str) {
    host.shells.frame_reloaded(frame);
    // The new page knows no handle of the old one, and its window counts afresh.
    host.sockets.end_frame(frame);
    let session = host.frames.get(frame);
    // Before the drop: a request of the old page that registers late sees the new page.
    if let Some(session) = &session {
        session.next_page();
    }
    // The new page did not ask: a folder taken now would go to it.
    host.folder_requests.drop_of(frame);
    if let Some(session) = session {
        host.fs.frame_reloaded(frame);
        // The new page runs a new MCP server; the agent's next call connects to it.
        session.mcp.reset();
        host.model_jobs()
            .cancel_owned_by(&crate::model_jobs::JobOwner {
                extension_id: session.extension_id,
                frame: session.frame.clone(),
            });
        host.permissions.frame_ended(session.extension_id);
        // This frame's window now knows it and keeps events for it: what an accepted invitation
        // held for a frame of its extension goes out (spec 057 T041). Not at `extension_frame_open`,
        // whose events reach the window before it learns the frame's id and are dropped there.
        host.peers
            .frame_opened(session.extension_id, &session.frame);
    }
}

/// haex-vault's window answers a dialog an extension asked for (`extension_dialog_confirm`).
#[tauri::command]
pub async fn extension_dialog_resolve(
    state: State<'_, AppState>,
    request_id: String,
    confirmed: bool,
) -> Result<()> {
    state.extensions().resolve_dialog(&request_id, confirmed);
    Ok(())
}

/// haex-vault's window answers a folder chooser of an extension (`extension_encrypted_folder_choose`,
/// spec 048 FR-036). Only haex-vault's window reaches this command.
#[tauri::command]
pub async fn extension_encrypted_folder_choose_resolve(
    state: State<'_, AppState>,
    request_id: String,
    answer: crate::extensions::encrypted_folder_choose::ChooseAnswer,
) -> Result<()> {
    state.extensions().encrypted.resolve(&request_id, answer);
    Ok(())
}

/// haex-vault's window answers its folder dialog for an extension (spec 131): `None` is cancel. Only
/// haex-vault's window reaches this command. A protected folder is an error and the dialog stays.
#[tauri::command]
pub async fn extension_folder_resolve(
    state: State<'_, AppState>,
    request_id: String,
    path: Option<String>,
) -> std::result::Result<(), BridgeError> {
    let host = state.extensions();
    crate::extensions::fs::folder_requests::resolve_choice(&host, &request_id, path.as_deref())
}

#[cfg(test)]
#[path = "frames_close_tests.rs"]
mod frames_close_tests;

/// The SDK's event type for a changed context.
pub const CONTEXT_CHANGED: &str = "haextension:context:changed";

/// Hands haex-vault's events to its own window.
pub(crate) struct WindowEmitter<R: Runtime = tauri::Wry>(pub(crate) AppHandle<R>);

impl<R: Runtime> Emit for WindowEmitter<R> {
    fn emit(&self, event: &str, payload: Value) {
        if let Err(error) = self.0.emit(event, payload) {
            log::warn!("{event} not delivered: {error}");
        }
    }
}

/// Relays one request of an extension frame (contracts/bridge.md §Weiterleitung). Always answers
/// in the SDK form `{id, result}` or `{id, error}`; an unknown frame is a security violation.
#[tauri::command]
pub async fn extension_bridge_call(
    app: AppHandle,
    state: State<'_, AppState>,
    frame: String,
    id: Value,
    method: String,
    params: Option<Value>,
) -> Result<Value> {
    let host = state.extensions();
    let Some(session) = host.frames.get(&frame) else {
        return Ok(answer(
            id,
            Err(BridgeError::new(
                ExtensionErrorCode::SecurityViolation,
                "unknown frame",
            )),
        ));
    };
    let db = active_database(&state)?;
    let device = current_device_uuid(&app, &db)?;
    let ctx = CallContext {
        db,
        host,
        session,
        device,
        backend_deadline: None,
        emitter: Arc::new(WindowEmitter(app.clone())),
    };
    let params = params.unwrap_or(Value::Null);
    // The header calls of one frame are handled in the order they came in (spec 090); every other
    // method stays concurrent.
    let _turn = if method == HEADER_METHOD {
        Some(ctx.session.header.turn().await)
    } else {
        None
    };
    let outcome = tauri::async_runtime::spawn_blocking(move || call(&ctx, &method, &params))
        .await
        .unwrap_or_else(|e| {
            Err(BridgeError::new(
                ExtensionErrorCode::Database,
                format!("bridge task: {e}"),
            ))
        });
    Ok(answer(id, outcome))
}

/// haex-vault's window reports its color scheme, language and the colour token map of the scheme
/// shown (for `extension_context_get`, spec 108); when any changed, every open frame hears
/// `haextension:context:changed {context}` (T084). Only haex-vault's own window can call this; an
/// extension reaches nothing but `extension_bridge_call`.
#[tauri::command]
pub async fn extension_host_context_set(
    app: AppHandle,
    state: State<'_, AppState>,
    theme: String,
    locale: String,
    tokens: BTreeMap<String, String>,
) -> Result<()> {
    let host = state.extensions();
    if !host.set_context(&theme, &locale, &tokens) {
        return Ok(());
    }
    // Without an open vault there is no frame to tell.
    let Ok(db) = active_database(&state) else {
        return Ok(());
    };
    let device = current_device_uuid(&app, &db)?;
    let data = json!({ "context": context_of(&host, device) });
    let emitter = WindowEmitter(app);
    for extension_id in host.frames.extensions() {
        emit_to_frames(&emitter, &host, extension_id, CONTEXT_CHANGED, &data);
    }
    Ok(())
}
