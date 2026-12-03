//! The main device's link in the running app (spec 024, FR-023, FR-024,
//! research R11): shows a code, waits for the new installation to announce
//! itself at the code's rendezvous, dials it, and runs
//! [`crate::sync::link::host`] on the stream, with the user's decision
//! coming from a command.
//!
//! One code is live at a time; a new one replaces the old. The code ends
//! when it is used (the new installation's meeting arrived), cancelled, out
//! of time, or with the vault session.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::error::HaexError;
use crate::storage::query;
use crate::sync::handshake::local_schema;
use crate::sync::keys;
use crate::sync::link::code::{LinkCode, CODE_LIFETIME};
use crate::sync::link::error::LinkError;
use crate::sync::link::host::{self, Decision, Host, Outcome};
use crate::sync::link::path_log::{LinkTimings, Outcome as PathOutcome};
use crate::sync::link::path_watch::{DirectContext, PathWatch};
use crate::sync::link::rendezvous::Rendezvous;
use crate::sync::link::status::{LinkCodeInfo, LinkProgress, LinkingStage, LinkingStatus};
use crate::sync::link::text;
use crate::sync::registry::SyncRuntime;
use crate::sync::servers;

/// How long the dial of the new installation may take.
const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
/// How long one dial may take before a newer meeting is tried (spec 043): the first meeting can
/// lack the relay a device behind a NAT is reachable through, and the new installation sends a new
/// meeting every few seconds.
const DIAL_ATTEMPT: Duration = Duration::from_secs(6);
/// How long a proven new device may wait for the user's answer.
const DECISION_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// How long the new device gets to read the last message before this side
/// closes the connection.
const CLOSE_GRACE: Duration = Duration::from_secs(3);
/// How far the transfer moves inside one percent before the interface is told again (spec 106,
/// research R3): a megabyte, the unit the speed is shown in.
const ANNOUNCE_BYTES: u64 = 1_000_000;

/// What the frontend is told whenever the link changes.
pub type Emit = Arc<dyn Fn(Option<LinkingStatus>) + Send + Sync>;

/// Where the live code stands.
enum Slot {
    Idle,
    CodeShown {
        id: u64,
        cancel: CancellationToken,
    },
    Awaiting {
        id: u64,
        name: String,
        decide: Option<oneshot::Sender<Decision>>,
        /// Set once the user said yes and the snapshot goes over.
        progress: Option<LinkProgress>,
        /// The new device's endpoint id as hex, for `connection_paths` (spec 106).
        remote_id: String,
        link_id: Option<String>,
        cancel: CancellationToken,
    },
    /// A paused link is being continued by the new device (spec 106): shown as a transfer, with
    /// progress counted over every attempt. Nothing to answer, nothing to cancel here.
    Continuing {
        name: Option<String>,
        link_id: String,
        progress: LinkProgress,
    },
}

impl Slot {
    /// What the interface is told about this slot, `None` when idle.
    fn status(&self) -> Option<LinkingStatus> {
        match self {
            Slot::Idle => None,
            Slot::CodeShown { .. } => Some(LinkingStatus {
                stage: LinkingStage::CodeShown,
                new_device_name: None,
                progress: None,
                remote_id: None,
                link_id: None,
            }),
            Slot::Continuing {
                name,
                link_id,
                progress,
            } => Some(LinkingStatus {
                stage: LinkingStage::Transferring,
                new_device_name: name.clone(),
                progress: Some(*progress),
                remote_id: None,
                link_id: Some(link_id.clone()),
            }),
            Slot::Awaiting {
                name,
                progress,
                remote_id,
                link_id,
                ..
            } => Some(LinkingStatus {
                stage: if progress.is_some() {
                    LinkingStage::Transferring
                } else {
                    LinkingStage::AwaitingConfirmation
                },
                new_device_name: Some(name.clone()),
                progress: *progress,
                remote_id: Some(remote_id.clone()),
                link_id: link_id.clone(),
            }),
        }
    }
}

struct Shared {
    slot: Mutex<Slot>,
    next_id: Mutex<u64>,
    emit: Emit,
}

/// The link state of a main device.
#[derive(Clone)]
pub struct LinkHost {
    shared: Arc<Shared>,
}

impl LinkHost {
    /// Creates an idle host that reports link status changes through `emit`.
    pub fn new(emit: Emit) -> Self {
        Self {
            shared: Arc::new(Shared {
                slot: Mutex::new(Slot::Idle),
                next_id: Mutex::new(0),
                emit,
            }),
        }
    }

    /// A continued link has come this far. Shown only while nothing else is on screen: a code or a
    /// new device that waits for its answer comes first.
    pub fn resume_progress(&self, name: Option<String>, progress: LinkProgress) {
        self.resume_progress_with_id([0; 32], name, progress);
    }

    pub fn resume_progress_with_id(
        &self,
        link_id: [u8; 32],
        name: Option<String>,
        progress: LinkProgress,
    ) {
        let mut slot = self.shared.slot();
        if !matches!(&*slot, Slot::Idle | Slot::Continuing { .. }) {
            return;
        }
        *slot = Slot::Continuing {
            name,
            link_id: crate::sync::keys::hex(&link_id),
            progress,
        };
        drop(slot);
        self.shared.announce();
    }

    /// A continuation ended, linked or not: what it showed goes.
    pub fn resume_ended(&self) {
        let mut slot = self.shared.slot();
        if !matches!(&*slot, Slot::Continuing { .. }) {
            return;
        }
        *slot = Slot::Idle;
        drop(slot);
        self.shared.announce();
    }

    /// A continuation's terminal event clears only that link's displayed status.
    pub fn resume_ended_with_id(&self, link_id: &[u8; 32]) {
        let link_id = crate::sync::keys::hex(link_id);
        let mut slot = self.shared.slot();
        if !matches!(&*slot, Slot::Continuing { link_id: current, .. } if current == &link_id) {
            return;
        }
        *slot = Slot::Idle;
        drop(slot);
        self.shared.announce();
    }

    /// The endpoint id as hex of the new device of the link on screen, when there is one.
    pub fn live_remote(&self) -> Option<String> {
        match &*self.shared.slot() {
            Slot::Awaiting { remote_id, .. } => Some(remote_id.clone()),
            _ => None,
        }
    }

    /// The link in progress, for `sync_status`.
    pub fn status(&self) -> Option<LinkingStatus> {
        self.shared.slot().status()
    }

    /// Shows a new code and starts waiting for the new installation. Only a
    /// main device may (FR-024); the backend checks, not only the interface. The text of the
    /// code carries `vault_name` and the vault's servers (spec 085).
    pub async fn create_code(
        &self,
        runtime: &Arc<SyncRuntime>,
        vault_name: &str,
    ) -> Result<LinkCodeInfo, HaexError> {
        let replica = Arc::clone(&runtime.replica);
        let (is_main, config) = tokio::task::spawn_blocking(move || {
            query::read(replica.db(), |r| {
                Ok((keys::vault_secret(r)?.is_some(), servers::read(r)?))
            })
        })
        .await
        .map_err(|e| HaexError::CrdtInit {
            reason: format!("link task: {e}"),
        })??;
        if !is_main {
            return Err(HaexError::NotMainDevice);
        }

        let code = LinkCode::generate();
        let expires_at = now_ms() + CODE_LIFETIME.as_millis() as u64;
        let cancel = runtime.cancel.child_token();
        let id = {
            let mut next = self
                .shared
                .next_id
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *next += 1;
            *next
        };
        self.shared.replace(Slot::CodeShown {
            id,
            cancel: cancel.clone(),
        });
        self.shared.announce();
        let link_text = text::build(&code, vault_name, &config);
        let info = LinkCodeInfo {
            code: code.display(),
            qr_svg: text::qr_svg(&link_text),
            text: link_text,
            expires_at,
        };
        let (runtime, shared) = (Arc::clone(runtime), Arc::clone(&self.shared));
        tokio::spawn(async move {
            let result = drive(&runtime, &shared, id, &code, &cancel, expires_at).await;
            match result {
                Ok(Outcome::Linked { name, .. }) => {
                    log::info!("sync: linked a new device ({name})")
                }
                Ok(Outcome::Rejected) => log::info!("sync: a new device was declined"),
                Err(error) => log::info!("sync: the link ended without linking: {error}"),
            }
            shared.finish(id);
        });
        Ok(info)
    }

    /// Ends the live code, if any.
    pub fn cancel(&self) {
        self.shared.replace(Slot::Idle);
        self.shared.announce();
    }

    /// The user's yes for the new device, as a main device or not.
    pub fn confirm(&self, as_main: bool) -> Result<(), HaexError> {
        self.decide(Decision::Accept { as_main })
    }

    /// The user's no.
    pub fn reject(&self) -> Result<(), HaexError> {
        self.decide(Decision::Reject)
    }

    /// Consumes the pending decision sender and attempts to send the user's answer.
    /// Returns `InvalidInput` if no device awaits an answer or one was already sent.
    fn decide(&self, decision: Decision) -> Result<(), HaexError> {
        let mut slot = self.shared.slot();
        match &mut *slot {
            Slot::Awaiting { decide, .. } => match decide.take() {
                Some(tx) => {
                    let _ = tx.send(decision);
                    Ok(())
                }
                None => Err(HaexError::InvalidInput {
                    reason: "the link was decided already".into(),
                }),
            },
            _ => Err(HaexError::InvalidInput {
                reason: "no new device waits for an answer".into(),
            }),
        }
    }
}

impl Shared {
    /// Locks the live code slot, recovering its contents if the mutex is poisoned.
    fn slot(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Puts `next` in the slot, cancelling the code it replaces.
    fn replace(&self, next: Slot) {
        let old = std::mem::replace(&mut *self.slot(), next);
        match old {
            Slot::CodeShown { cancel, .. } | Slot::Awaiting { cancel, .. } => cancel.cancel(),
            Slot::Idle | Slot::Continuing { .. } => {}
        }
    }

    /// Emits the current link status, or `None` when the host is idle.
    fn announce(&self) {
        let status = self.slot().status();
        (self.emit)(status);
    }

    /// Back to idle when `id` is still the live code.
    fn finish(&self, id: u64) {
        let mut slot = self.slot();
        let mine = matches!(
            &*slot,
            Slot::CodeShown { id: live, .. } | Slot::Awaiting { id: live, .. } if *live == id
        );
        if !mine {
            return;
        }
        *slot = Slot::Idle;
        drop(slot);
        self.announce();
    }

    /// Records and announces a device awaiting approval if `id` is still shown.
    fn awaiting(
        &self,
        id: u64,
        name: String,
        remote_id: String,
        decide: oneshot::Sender<Decision>,
    ) {
        let mut slot = self.slot();
        if let Slot::CodeShown { id: live, cancel } = &*slot {
            if *live == id {
                let cancel = cancel.clone();
                *slot = Slot::Awaiting {
                    id,
                    name,
                    decide: Some(decide),
                    progress: None,
                    remote_id,
                    link_id: None,
                    cancel,
                };
                drop(slot);
                self.announce();
            }
        }
    }

    /// Records and announces how far the snapshot has come, if `id` is still live. Announces when
    /// the whole percent changes or the total does, and also after every [`ANNOUNCE_BYTES`] inside one
    /// percent, so a large vault does not flood the interface with events and the speed on the
    /// screen (which averages over a few seconds) still gets a sample every megabyte.
    #[cfg(test)]
    fn transferred(&self, id: u64, progress: LinkProgress) {
        self.transferred_with_id(id, [0; 32], progress);
    }

    fn transferred_with_id(&self, id: u64, link_id: [u8; 32], progress: LinkProgress) {
        let mut slot = self.slot();
        let Slot::Awaiting {
            id: live,
            progress: shown,
            link_id: stored_link_id,
            ..
        } = &mut *slot
        else {
            return;
        };
        if *live != id
            || shown.is_some_and(|s| {
                s.percent() == progress.percent()
                    && s.total == progress.total
                    && progress.done.saturating_sub(s.done) < ANNOUNCE_BYTES
            })
        {
            return;
        }
        *shown = Some(progress);
        *stored_link_id = Some(crate::sync::keys::hex(&link_id));
        drop(slot);
        self.announce();
    }
}

/// Everything one code does, from waiting for the meeting to the end of the
/// exchange.
async fn drive(
    runtime: &Arc<SyncRuntime>,
    shared: &Arc<Shared>,
    id: u64,
    code: &LinkCode,
    cancel: &CancellationToken,
    expires_at: u64,
) -> Result<Outcome, LinkError> {
    let mut rendezvous = Rendezvous::open(runtime, code).await?;
    let addr = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(LinkError::Aborted(crate::sync::link::wire::AbortReason::Cancelled)),
        found = rendezvous.first(expires_at) => found?,
    };
    // The code counts as used from here on.
    let direct_offered = addr.ip_addrs().count();
    let dialed = dial(runtime, &mut rendezvous, addr).await;
    rendezvous.close().await;
    let connection = dialed?;
    let remote = *connection.remote_id().as_bytes();
    let started = std::time::Instant::now();
    let watch = PathWatch::start(
        Arc::clone(runtime.node.connections()),
        remote,
        DirectContext {
            direct_offered,
            bound_to_one_address: crate::sync::endpoint::app_bind_addr().is_some(),
            relays: format!("{} in use", runtime.node.relay_count()),
        },
    );
    let (mut send, mut recv) = match connection.open_bi().await {
        Ok(streams) => streams,
        Err(error) => {
            let timings = LinkTimings::default();
            log::info!(
                "{}",
                timings.line(
                    "hosting",
                    PathOutcome::Failed,
                    started.elapsed(),
                    &watch.finish()
                )
            );
            return Err(LinkError::List(error.to_string()));
        }
    };

    let (decide, answer) = oneshot::channel();
    let on_new_device = {
        let shared = Arc::clone(shared);
        move |new: host::NewDevice| {
            shared.awaiting(id, new.name, crate::sync::keys::hex(&remote), decide)
        }
    };
    let decision = async {
        tokio::select! {
            answer = answer => answer.unwrap_or(Decision::Reject),
            _ = cancel.cancelled() => Decision::Reject,
            _ = tokio::time::sleep(DECISION_TIMEOUT) => Decision::Reject,
        }
    };
    let on_progress = {
        let shared = Arc::clone(shared);
        move |link_id: [u8; 32], progress: LinkProgress| {
            shared.transferred_with_id(id, link_id, progress)
        }
    };
    let host = Host {
        replica: &runtime.replica,
        keys: &runtime.keys,
        vault: runtime.vault,
        code,
        schema: local_schema(),
        now_ms: now_ms(),
    };
    let mut timings = LinkTimings::default();
    let outcome = host::run(
        &mut send,
        &mut recv,
        remote,
        &host,
        on_new_device,
        decision,
        on_progress,
        &mut timings,
    )
    .await;
    let ended = match &outcome {
        Ok(Outcome::Linked { .. }) => PathOutcome::Linked,
        Ok(Outcome::Rejected) => PathOutcome::Declined,
        Err(_) => PathOutcome::Failed,
    };
    log::info!(
        "{}",
        timings.line("hosting", ended, started.elapsed(), &watch.finish())
    );
    let _ = send.finish();
    if matches!(outcome, Ok(Outcome::Linked { .. })) {
        // The list changed behind `VaultDb`, so tell the session and
        // presence the way a commit would (spec 024, FR-007).
        (runtime.wake)();
        runtime.node.announce_devices_changed();
    } else {
        // The last thing sent (a decline, an abort) must arrive before the
        // connection closes: closing at once can drop it. The new device
        // closes when it has read it.
        let _ = tokio::time::timeout(CLOSE_GRACE, connection.closed()).await;
    }
    connection.close(0u32.into(), b"done");
    outcome
}

/// Dials the new installation at `addr`; when a dial does not get through, at the newest meeting
/// that arrived meanwhile, until [`DIAL_TIMEOUT`].
async fn dial(
    runtime: &Arc<SyncRuntime>,
    rendezvous: &mut Rendezvous,
    mut addr: iroh::EndpointAddr,
) -> Result<iroh::endpoint::Connection, LinkError> {
    let deadline = tokio::time::Instant::now() + DIAL_TIMEOUT;
    loop {
        let attempt =
            DIAL_ATTEMPT.min(deadline.saturating_duration_since(tokio::time::Instant::now()));
        match tokio::time::timeout(attempt, runtime.node.dial_link(addr.clone())).await {
            Ok(Ok(connection)) => return Ok(connection),
            Ok(Err(error)) if tokio::time::Instant::now() >= deadline => {
                return Err(LinkError::List(error.to_string()))
            }
            Ok(Err(error)) => {
                log::info!("sync: dialing the new device failed, trying again: {error}");
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            Err(_) if tokio::time::Instant::now() >= deadline => return Err(LinkError::TimedOut),
            Err(_) => log::info!("sync: dialing the new device takes long, trying again"),
        }
        if let Some(newer) = rendezvous.latest() {
            addr = newer;
        }
    }
}

/// Returns milliseconds since the Unix epoch, or zero if the clock precedes it.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "host_task_tests.rs"]
mod tests;
