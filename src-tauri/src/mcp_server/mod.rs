//! haex-vault as MCP server for external agents (spec 021, ADR-0005): Claude Code, Codex and other MCP
//! clients start the haex-vault executable with `--mcp-agent` as their MCP server, register in haex-vault's
//! window, and then call the actions their rights cover. Off by default, per device, and only while
//! a vault is open (FR-001, FR-002).

pub mod agent_log;
mod attach;
mod callee;
pub mod command_tool;
pub mod commands;
pub mod connection;
pub mod delegates;
pub mod dispatch;
pub mod endpoint;
pub mod extension_tools;
pub mod grant_rows;
pub mod grants;
pub mod hello;
pub mod helper;
pub mod http;
pub mod http_session;
pub mod live;
pub mod manage;
pub mod manage_commands;
mod memory_calls;
pub mod memory_rights;
pub mod oauth;
mod oauth_flow;
mod oauth_http;
pub mod oauth_rows;
pub mod password_env;
pub mod prompts;
pub mod redact;
mod registration;
pub mod registry;
pub mod results;
pub mod server;
pub mod session;
pub mod settings;

#[cfg(test)]
mod agent_log_tests;
#[cfg(test)]
mod close_tests;
#[cfg(test)]
mod command_tool_tests;
#[cfg(test)]
mod commands_tests;
#[cfg(test)]
mod desktop_rights_tests;
#[cfg(test)]
mod dispatch_tests;
#[cfg(test)]
mod endpoint_tests;
#[cfg(test)]
mod grant_rows_tests;
#[cfg(test)]
mod grants_tests;
#[cfg(test)]
mod hello_tests;
#[cfg(test)]
mod helper_tests;
#[cfg(test)]
mod http_tests;
#[cfg(test)]
mod manage_tests;
#[cfg(test)]
mod memory_rights_tests;
#[cfg(test)]
mod oauth_tests;
#[cfg(test)]
mod prompts_tests;
#[cfg(test)]
mod registry_tests;

use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use ts_rs::TS;
use uuid::Uuid;

use self::connection::now_millis;
use self::hello::CloseReason;
use self::prompts::{
    new_call_prompts, new_registration_prompts, CallPromptEvent, CallPrompts,
    RegistrationPromptEvent, RegistrationPrompts, CALL_TIMEOUT, EVENT_AGENTS_CHANGED,
    EVENT_CALL_REQUEST, EVENT_PROMPT_CLOSED, EVENT_REGISTRATION_REQUEST, REGISTRATION_TIMEOUT,
};
use self::server::{Limits, Notice, Notifier, Running, StartArgs, StartError};
use crate::adapters::cli_delegate::haex_mcp::HaexAccess;
use crate::chat::session::ChatState;
use crate::locks::lock_or_recover;
use crate::state::AppState;
use crate::vault_gate::VaultDb;

/// The state of the access as the settings show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/types/bindings/")]
pub enum McpRunState {
    Off,
    Running,
    /// Another haex-vault serves the same vault on this device.
    InUse,
    NoVault,
    NotAvailable,
}

#[derive(Default)]
struct Slot {
    running: Option<Running>,
    in_use: bool,
    /// The device's external access as last applied.
    external: bool,
}

/// The MCP access of this process; a Tauri managed state.
pub struct McpServer {
    prompts: RegistrationPrompts,
    calls: CallPrompts,
    delegates: Arc<delegates::DelegateHub>,
    notify: Mutex<Option<Notifier>>,
    configuration: tokio::sync::Mutex<()>,
    slot: tokio::sync::Mutex<Slot>,
}

impl Default for McpServer {
    fn default() -> Self {
        Self {
            prompts: new_registration_prompts(),
            calls: new_call_prompts(),
            delegates: Arc::default(),
            notify: Mutex::new(None),
            configuration: tokio::sync::Mutex::new(()),
            slot: tokio::sync::Mutex::new(Slot::default()),
        }
    }
}

impl McpServer {
    /// Connects the dialogs and notices to the window; called from `setup()`.
    pub fn attach<R: Runtime>(&self, app: &AppHandle<R>) {
        let handle = app.clone();
        self.prompts.set_emitter(Arc::new(move |id, question| {
            let event = RegistrationPromptEvent {
                request_id: id.to_owned(),
                expires_at: expires_at(REGISTRATION_TIMEOUT),
                question: question.clone(),
            };
            handle.emit(EVENT_REGISTRATION_REQUEST, event).is_ok()
        }));
        let handle = app.clone();
        self.calls.set_emitter(Arc::new(move |id, question| {
            let event = CallPromptEvent {
                request_id: id.to_owned(),
                expires_at: expires_at(CALL_TIMEOUT),
                question: question.clone(),
            };
            handle.emit(EVENT_CALL_REQUEST, event).is_ok()
        }));
        let handle = app.clone();
        *lock_or_recover(&self.notify) = Some(Arc::new(move |notice| {
            let sent = match notice {
                Notice::Changed => handle.emit(EVENT_AGENTS_CHANGED, ()),
                Notice::PromptClosed(closed) => handle.emit(EVENT_PROMPT_CLOSED, closed),
                Notice::Disconnected(agent) | Notice::BrowserRightLost(agent) => {
                    end_browser_session(&handle, agent);
                    Ok(())
                }
            };
            if let Err(error) = sent {
                log::warn!("mcp server: could not tell the window: {error}");
            }
        }));
    }

    pub fn prompts(&self) -> &RegistrationPrompts {
        &self.prompts
    }

    pub fn calls(&self) -> &CallPrompts {
        &self.calls
    }

    /// How a delegate in the chat reaches haex-vault (US6).
    pub fn delegate_access(&self) -> Arc<dyn HaexAccess> {
        Arc::clone(&self.delegates) as Arc<dyn HaexAccess>
    }

    pub(super) fn notifier(&self) -> Notifier {
        lock_or_recover(&self.notify)
            .clone()
            .unwrap_or_else(|| Arc::new(|_| {}))
    }

    /// Applies the device's external access `enabled` (spec 102 FR-011): on a platform with
    /// delegates the server runs whatever it says and only opens or closes itself to programs
    /// outside haex-vault, so delegates keep their connections; elsewhere it runs only while the
    /// access is on.
    pub async fn apply(&self, state: &AppState, chat: &ChatState, device: Uuid, enabled: bool) {
        let _configuration = self.configuration.lock().await;
        self.apply_locked(state, chat, device, enabled).await;
    }

    async fn apply_locked(&self, state: &AppState, chat: &ChatState, device: Uuid, enabled: bool) {
        let mut slot = self.slot.lock().await;
        let runs = enabled || crate::platform::capabilities().cli_delegates;
        let switchable = slot
            .running
            .as_ref()
            .is_some_and(|running| !running.core().token.is_cancelled());
        if runs && switchable {
            let kept_port = match state.database() {
                Ok(db) if enabled => read_kept_port(&db, device).await,
                _ => None,
            };
            let http_port = crate::platform::capabilities()
                .mcp_http
                .then(|| kept_port.unwrap_or(0))
                .filter(|_| enabled);
            let applied = if let Some(running) = slot.running.as_mut() {
                match running.set_external(enabled, http_port).await {
                    Ok(()) => {
                        if let Ok(db) = state.database() {
                            keep_port(&db, device, running, kept_port).await;
                        }
                        true
                    }
                    Err(error) => {
                        log::warn!("mcp server: {error}");
                        false
                    }
                }
            } else {
                false
            };
            if applied {
                slot.external = enabled;
            }
            drop(slot);
            self.notifier()(Notice::Changed);
            return;
        }
        if let Some(running) = slot.running.take() {
            running.stop(CloseReason::Disabled).await;
        }
        slot.in_use = false;
        if runs {
            match state.database() {
                Ok(db) => {
                    let kept_port = read_kept_port(&db, device).await;
                    let capabilities = crate::platform::capabilities();
                    let args = StartArgs {
                        db: db.clone(),
                        device,
                        socket_dir: endpoint::default_socket_dir(),
                        parent: state.gate().token(),
                        catalog: chat.action_catalog.clone(),
                        extension_tools: chat.extension_tools.clone(),
                        vault_changes: state.vault_changes().clone(),
                        bridge: chat.action_bridge.clone(),
                        native: chat.native_actions.clone(),
                        command_tool: command_tool::for_device(chat.children()),
                        prompts: self.prompts.clone(),
                        calls: self.calls.clone(),
                        delegates: Arc::clone(&self.delegates),
                        notify: self.notifier(),
                        limits: Limits::default(),
                        http_port: capabilities.mcp_http.then(|| kept_port.unwrap_or(0)),
                        program_way: capabilities.mcp_helper,
                        external: enabled,
                    };
                    match server::start(args).await {
                        Ok(running) => {
                            keep_port(&db, device, &running, kept_port).await;
                            slot.running = Some(running);
                            self.delegates.set_unavailable(None);
                        }
                        Err(error) => {
                            log::warn!("mcp server: {error}");
                            slot.in_use = error == StartError::InUse;
                            self.delegates.set_unavailable(Some(error.to_string()));
                        }
                    }
                }
                Err(error) => log::warn!("mcp server: no open vault: {error}"),
            }
        }
        slot.external = enabled;
        drop(slot);
        self.notifier()(Notice::Changed);
    }

    /// Stops the server when the vault closes. It holds a `VaultDb`, and this state outlives the
    /// session, so a server left here would keep the gate's drain waiting until its limit.
    async fn release(&self) {
        let running = self.slot.lock().await.running.take();
        if let Some(running) = running {
            running.stop(CloseReason::VaultClosed).await;
        }
    }

    /// The running server's shared state, to reach its connections.
    pub async fn core(&self) -> Option<Arc<server::Core>> {
        let slot = self.slot.lock().await;
        slot.running
            .as_ref()
            .map(|running| Arc::clone(running.core()))
            .filter(|core| !core.token.is_cancelled())
    }

    /// The port the HTTP way listens on now, while the access runs.
    pub async fn http_port(&self) -> Option<u16> {
        let slot = self.slot.lock().await;
        slot.running
            .as_ref()
            .filter(|running| !running.core().token.is_cancelled())
            .and_then(Running::http_address)
            .map(|address| address.port())
    }

    /// The state for the settings.
    pub async fn run_state(&self, vault_open: bool) -> McpRunState {
        if !settings::available() {
            return McpRunState::NotAvailable;
        }
        if !vault_open {
            return McpRunState::NoVault;
        }
        // The state of the external access: a server that runs for the delegates alone is "off"
        // to the person (spec 102 FR-011).
        let slot = self.slot.lock().await;
        match (&slot.running, slot.in_use && slot.external) {
            (Some(running), _)
                if !running.core().token.is_cancelled() && running.core().external() =>
            {
                McpRunState::Running
            }
            (_, true) => McpRunState::InUse,
            _ => McpRunState::Off,
        }
    }
}

/// The HTTP port this device used last, so an agent's configuration stays valid.
async fn read_kept_port(db: &VaultDb, device: Uuid) -> Option<u16> {
    db.read(move |q| settings::read_http_port(q, device))
        .await
        .unwrap_or_else(|error| {
            log::warn!("mcp server: could not read the HTTP port: {error}");
            None
        })
}

/// Keeps the port the HTTP way of `running` listens on, when it is a new one.
async fn keep_port(db: &VaultDb, device: Uuid, running: &Running, kept_port: Option<u16>) {
    let port = running.http_address().map(|address| address.port());
    if let Some(port) = port.filter(|port| Some(*port) != kept_port) {
        if let Err(error) = db
            .write(move |tx| settings::write_http_port(tx, device, port))
            .await
        {
            log::warn!("mcp server: could not keep the HTTP port: {error}");
        }
    }
}

/// When a prompt that waits `timeout` from now ends, in Unix milliseconds.
pub(crate) fn expires_at(timeout: std::time::Duration) -> i64 {
    now_millis().saturating_add(i64::try_from(timeout.as_millis()).unwrap_or(i64::MAX))
}

/// Ends the browser session of `agent` (spec 065 T058): it disconnected, was revoked or lost the
/// browser rights; its tabs go back to the user.
pub(crate) fn end_browser_session<R: Runtime>(app: &AppHandle<R>, agent: Uuid) {
    let Some(sessions) = app.try_state::<crate::agent_browser::sessions::BrowserSessions>() else {
        return;
    };
    let sessions = sessions.inner().clone();
    tauri::async_runtime::spawn(async move {
        sessions
            .end(&crate::caller::Caller::ExternalAgent {
                id: agent.to_string(),
            })
            .await;
    });
}

/// Starts the server for the vault that just opened: open to programs outside when this device
/// turned the access on (FR-001), for the delegates in the chat alone otherwise, on a platform that
/// has them (spec 102 FR-004, FR-011). Whenever it was started, it stops when the vault closes.
pub fn start_for_active_instance<R: Runtime>(app: &AppHandle<R>, state: &AppState) {
    if !settings::available() {
        return;
    }
    let app = app.clone();
    let token = state.gate().token();
    let spawned = state.gate().spawn(async move {
        start_as_set(&app).await;
        token.cancelled().await;
        app.state::<McpServer>().release().await;
    });
    if let Err(error) = spawned {
        log::warn!("mcp server: not started: {error}");
    }
}

/// Starts the server as this device's settings say.
async fn start_as_set<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    let chat = app.state::<ChatState>();
    let server = app.state::<McpServer>();
    let device = match commands::open_device(app, &state).await {
        Ok(device) => device,
        Err(error) => {
            log::warn!("mcp server: no device: {error}");
            return;
        }
    };
    let enabled = match state.database() {
        Ok(db) => db
            .read(move |q| settings::read_enabled(q, device))
            .await
            .unwrap_or(false),
        Err(_) => false,
    };
    if enabled || crate::platform::capabilities().cli_delegates {
        server.apply(&state, &chat, device, enabled).await;
    }
}
