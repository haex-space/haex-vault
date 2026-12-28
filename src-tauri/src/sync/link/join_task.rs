//! The new installation's link in the running app (spec 024, FR-023 to
//! FR-025, research R11): creates its own vault, announces itself at the
//! code's rendezvous, accepts the main device's connection and runs
//! [`crate::sync::link::join`] on the stream. There is no vault session
//! yet, so this runs on its own, next to the start page.
//!
//! The vault it creates stays only when the link finished; on every other
//! end it is removed, and nothing of the main device stays with it.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iroh::{Endpoint, RelayMode};
use tauri::{AppHandle, Runtime};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::error::HaexError;
use crate::instances::link_vault::LinkVault;
use crate::instances::passphrase::Passphrase;
use crate::locks::lock_or_recover;
use crate::sync::connections::ConnectionRegistry;
use crate::sync::link::code::{CodeError, LinkCode};
use crate::sync::link::error::LinkError;
use crate::sync::link::join::Stage;
use crate::sync::link::path_log::{LinkTimings, Outcome as PathOutcome};
use crate::sync::link::status::{LinkFailure, LinkJoinState};
use crate::sync::link::wire::AbortReason;
use crate::sync::replica::Replica;

mod exchange;
mod kept;
mod session;

use exchange::{exchange, wait_for_close};
use session::{drive, drive_resume, failure_of, is_over};

/// How long to wait for a main device to answer the meeting.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(90);
/// How often the meeting is renewed while searching.
const MEETING_INTERVAL: Duration = Duration::from_secs(5);
/// How long the first meeting waits for the endpoint's relay (spec 043): the host dials the first
/// meeting it sees, and without a relay in it a device behind a NAT cannot be reached.
const ONLINE_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the endpoint may take to bind.
const BIND_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the relays get to connect before the search goes on without them.
const RELAY_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the host may take to open its stream after connecting.
const STREAM_TIMEOUT: Duration = Duration::from_secs(30);
/// How long to wait for the host to close after `Done`, so the message is
/// not lost to an early close.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(10);

/// Where a join looks for its main device and how it is reachable itself.
#[derive(Debug, Clone)]
pub struct JoinConfig {
    pub nostr_relays: Vec<String>,
    pub relay_mode: RelayMode,
    /// Bind only this address; tests use loopback.
    pub bind_addr: Option<SocketAddr>,
    /// How long to wait for a main device to answer.
    pub search_timeout: Duration,
    /// The choice `nostr_relays` and `relay_mode` come from, kept with the resume record.
    pub servers: Option<crate::sync::servers::ServerConfig>,
}

impl JoinConfig {
    /// The built-in servers: a new installation has no settings yet.
    pub fn production() -> Self {
        Self::with_servers(crate::sync::servers::ServerConfig::default())
    }

    /// The given servers, besides the built-in ones unless switched off: for a
    /// vault whose devices use servers of their own, which a new installation
    /// cannot read from a vault it does not have yet.
    pub fn with_servers(servers: crate::sync::servers::ServerConfig) -> Self {
        Self {
            nostr_relays: servers.effective_nostr_relays(),
            relay_mode: servers.relay_mode(),
            bind_addr: crate::sync::endpoint::app_bind_addr(),
            search_timeout: SEARCH_TIMEOUT,
            servers: Some(servers),
        }
    }

    /// This config with the servers a paused link was started with; unchanged when its record
    /// holds none.
    fn with_stored(self, stored: Option<crate::sync::servers::ServerConfig>) -> Self {
        match stored {
            Some(servers) => Self {
                bind_addr: self.bind_addr,
                search_timeout: self.search_timeout,
                ..Self::with_servers(servers)
            },
            None => self,
        }
    }
}

/// What the user typed on the start page.
pub struct JoinArgs {
    pub code: String,
    pub vault_name: String,
    pub device_name: String,
    pub passphrase: Passphrase,
}

/// Tells the frontend the join changed.
pub type Emit = Arc<dyn Fn(&LinkJoinState) + Send + Sync>;

struct Running {
    state: LinkJoinState,
    cancel: CancellationToken,
    done: Arc<Notify>,
}

/// The join of this installation; one at a time.
#[derive(Clone, Default)]
pub struct LinkJoin {
    slot: Arc<Mutex<Option<Running>>>,
    /// The connections of the link endpoint this join binds (spec 106): the new installation has
    /// no vault session yet, so no node of the sync service lists them.
    connections: Arc<ConnectionRegistry>,
    /// Asks a paused link to try at once (spec 106).
    resume_now: crate::sync::link::resume_loop::ResumeNow,
    /// The passphrase of the link's vault, until the vault is open (spec 127, FR-019, FR-020).
    kept: kept::KeptPassphrase,
}

impl LinkJoin {
    /// Tries to continue a paused link now instead of at the next retry; does nothing in any other
    /// state.
    pub fn resume_now(&self) {
        self.resume_now.now();
    }

    /// The connections of the link endpoint, for `connection_paths`.
    pub fn connections(&self) -> &Arc<ConnectionRegistry> {
        &self.connections
    }

    /// Whether a join is running now (not finished, not failed). The vault of a running join
    /// carries the paused marker as well, but it is not one to offer for continuing.
    pub fn is_running(&self) -> bool {
        self.slot().as_ref().is_some_and(|r| !is_over(&r.state))
    }

    /// The state of the current or last join, `None` if there was none.
    pub fn status(&self) -> Option<LinkJoinState> {
        self.slot().as_ref().map(|r| r.state.clone())
    }

    /// Starts a join. Input the user can fix (name taken, passphrase too
    /// short) comes back as an error; everything after that is reported
    /// through `emit` and [`LinkJoin::status`].
    pub async fn start<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        emit: Emit,
        args: JoinArgs,
        config: JoinConfig,
    ) -> Result<LinkJoinState, HaexError> {
        if self.slot().as_ref().is_some_and(|r| !is_over(&r.state)) {
            return Err(HaexError::InvalidInput {
                reason: "a link is already in progress".into(),
            });
        }
        if args.device_name.trim().is_empty() {
            return Err(HaexError::InvalidInput {
                reason: "a device needs a name before it is linked".into(),
            });
        }
        let code = match LinkCode::parse(&args.code) {
            Ok(code) => code,
            Err(CodeError::Length | CodeError::Character) => {
                let state = LinkJoinState::Failed {
                    reason: LinkFailure::WrongCode,
                };
                self.set(
                    &emit,
                    CancellationToken::new(),
                    Arc::new(Notify::new()),
                    state.clone(),
                );
                return Ok(state);
            }
        };
        let cancel = CancellationToken::new();
        let done = Arc::new(Notify::new());
        let state = LinkJoinState::Searching;
        self.set(&emit, cancel.clone(), done.clone(), state.clone());
        let passphrase = Arc::new(args.passphrase);
        self.kept.keep(Arc::clone(&passphrase));
        let vault =
            match LinkVault::create(app, &args.vault_name, &args.device_name, passphrase).await {
                Ok(vault) => vault,
                Err(error) => {
                    self.clear_if(&done);
                    return Err(error);
                }
            };
        if cancel.is_cancelled() {
            vault.discard();
            let state = LinkJoinState::Failed {
                reason: LinkFailure::ConnectionLost,
            };
            self.set(&emit, cancel, done, state.clone());
            return Ok(state);
        }

        let this = self.clone();
        tokio::spawn(async move {
            let outcome = drive(&this, &emit, &cancel, &vault, &code, &config).await;
            this.conclude(&emit, cancel, done, vault, outcome);
        });
        Ok(state)
    }

    /// What a join ends with: a kept vault and `Done`, or a removed one and `Failed`.
    fn conclude(
        &self,
        emit: &Emit,
        cancel: CancellationToken,
        done: Arc<Notify>,
        vault: LinkVault,
        outcome: Result<(), LinkFailure>,
    ) {
        self.conclude_with(emit, cancel, done, vault, outcome, false);
    }

    fn conclude_with(
        &self,
        emit: &Emit,
        cancel: CancellationToken,
        done: Arc<Notify>,
        vault: LinkVault,
        outcome: Result<(), LinkFailure>,
        preserve_on_failure: bool,
    ) {
        let name = vault.name.clone();
        let end = match outcome {
            Ok(()) if cancel.is_cancelled() => {
                vault.discard();
                LinkJoinState::Failed {
                    reason: LinkFailure::ConnectionLost,
                }
            }
            Ok(()) => match vault.keep() {
                Ok(()) => LinkJoinState::Done { vault_name: name },
                Err(error) => {
                    log::warn!("sync: the linked vault could not be kept: {error}");
                    LinkJoinState::Failed {
                        reason: LinkFailure::ConnectionLost,
                    }
                }
            },
            Err(failure) => {
                if !preserve_on_failure || cancel.is_cancelled() {
                    vault.discard();
                }
                LinkJoinState::Failed { reason: failure }
            }
        };
        self.set(emit, cancel, done, end);
    }

    /// Goes on with a link that was paused when the app closed (spec 106, FR-015): opens the
    /// vault `name` again with its passphrase and lets the loop of a paused link dial the main
    /// device. Input the person can fix (a wrong passphrase) comes back as an error, everything
    /// after that through `emit` and [`LinkJoin::status`].
    pub async fn resume_after_restart<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        emit: Emit,
        name: &str,
        passphrase: Passphrase,
        config: JoinConfig,
    ) -> Result<LinkJoinState, HaexError> {
        if self.slot().as_ref().is_some_and(|r| !is_over(&r.state)) {
            return Err(HaexError::InvalidInput {
                reason: "a link is already in progress".into(),
            });
        }
        // Reserve the running slot before opening the vault. Removal and other resume commands
        // must see the in-flight restart while this await is running.
        let cancel = CancellationToken::new();
        let done = Arc::new(Notify::new());
        self.set(
            &emit,
            cancel.clone(),
            done.clone(),
            LinkJoinState::Searching,
        );
        let passphrase = Arc::new(passphrase);
        self.kept.keep(Arc::clone(&passphrase));
        let vault = match LinkVault::reopen(app, name, passphrase).await {
            Ok(vault) => vault,
            Err(error) => {
                self.clear_if(&done);
                return Err(error);
            }
        };
        let record = match resume::record_of(&vault.db) {
            Ok(Some(record)) => record,
            Ok(None) => {
                // A paused vault without the record of its link cannot be continued.
                vault.discard();
                self.clear_if(&done);
                return Err(HaexError::NotFound {
                    name: name.to_string(),
                });
            }
            Err(error) => {
                // A failed read does not prove that the paused vault is incomplete.
                self.clear_if(&done);
                return Err(error.into());
            }
        };
        if cancel.is_cancelled() {
            vault.discard();
            let state = LinkJoinState::Failed {
                reason: LinkFailure::ConnectionLost,
            };
            self.set(&emit, cancel, done, state.clone());
            return Ok(state);
        }
        let config = config.with_stored(resume::servers_of(&vault.db));
        let state = resume::paused_state(&record, false);
        self.set(&emit, cancel.clone(), done.clone(), state.clone());
        let this = self.clone();
        tokio::spawn(async move {
            let (outcome, preserve) =
                drive_resume(&this, &emit, &cancel, &vault, &config, record).await;
            this.conclude_with(&emit, cancel, done, vault, outcome, preserve);
        });
        Ok(state)
    }

    /// Cancels a join in progress; its vault is removed.
    pub async fn cancel(&self) {
        let Some((cancel, done)) = self
            .slot()
            .as_ref()
            .filter(|running| !is_over(&running.state))
            .map(|running| (running.cancel.clone(), Arc::clone(&running.done)))
        else {
            return;
        };
        cancel.cancel();
        loop {
            let notified = done.notified();
            let still_running = self.slot().as_ref().is_some_and(|running| {
                Arc::ptr_eq(&running.done, &done) && !is_over(&running.state)
            });
            if !still_running {
                return;
            }
            notified.await;
        }
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<Running>> {
        lock_or_recover(&self.slot)
    }

    fn set(&self, emit: &Emit, cancel: CancellationToken, done: Arc<Notify>, state: LinkJoinState) {
        let terminal = is_over(&state);
        if matches!(state, LinkJoinState::Failed { .. }) {
            self.kept.forget();
        }
        *self.slot() = Some(Running {
            state: state.clone(),
            cancel,
            done: Arc::clone(&done),
        });
        emit(&state);
        if terminal {
            done.notify_one();
        }
    }

    fn clear_if(&self, done: &Arc<Notify>) {
        let mut slot = self.slot();
        if slot
            .as_ref()
            .is_some_and(|running| Arc::ptr_eq(&running.done, done))
        {
            slot.take();
            self.kept.forget();
            done.notify_one();
        }
    }

    fn update(&self, emit: &Emit, state: LinkJoinState) {
        if let Some(running) = self.slot().as_mut() {
            running.state = state.clone();
        }
        emit(&state);
    }
}

#[path = "join_resume.rs"]
mod resume;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
