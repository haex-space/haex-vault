//! Everything one code does, from waiting for the meeting to the end of the link, and dialing the new installation.

use super::link_consent;
use super::{now_ms, Shared, CLOSE_GRACE, DECISION_TIMEOUT, DIAL_ATTEMPT, DIAL_TIMEOUT};
use crate::sync::handshake::local_schema;
use crate::sync::link::address_classes::AddressClasses;
use crate::sync::link::code::LinkCode;
use crate::sync::link::error::LinkError;
use crate::sync::link::host::{self, Decision, Host, Outcome};
use crate::sync::link::path_log::{LinkTimings, Outcome as PathOutcome};
use crate::sync::link::path_watch::{DirectContext, PathWatch};
use crate::sync::link::rendezvous::Rendezvous;
use crate::sync::link::status::LinkProgress;
use crate::sync::registry::SyncRuntime;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// Everything one code does, from waiting for the meeting to the end of the
/// exchange.
pub(super) async fn drive(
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
    let offered = AddressClasses::of(addr.ip_addrs());
    let dialed = dial(runtime, &mut rendezvous, addr).await;
    rendezvous.close().await;
    let connection = dialed?;
    let remote = *connection.remote_id().as_bytes();
    let started = std::time::Instant::now();
    let watch = PathWatch::start(
        Arc::clone(runtime.node.connections()),
        remote,
        DirectContext {
            offered,
            own: AddressClasses::of(runtime.node.addr().ip_addrs()),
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
            let (name, remote) = (new.name, crate::sync::keys::hex(&remote));
            shared.awaiting(id, name.clone(), remote.clone(), decide);
            link_consent::enter(&shared, id, &name, &remote)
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
        cancel,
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
pub(super) async fn dial(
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
