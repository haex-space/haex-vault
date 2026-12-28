//! What the running join does after the connection broke (spec 106, FR-010 to FR-013, research
//! R4, R8): it keeps the partly filled vault, shows the link as paused, and lets
//! [`resume_loop`](crate::sync::link::resume_loop) try to continue it on `haex-link-resume/2`.
//!
//! A child of [`super`], which owns the state it updates. The real tries (dial, exchange) are
//! here; the timing and the rules are the loop's.

use iroh::endpoint::{ConnectionError, VarInt};
use iroh::{EndpointAddr, RelayUrl};

use super::*;
use crate::storage::query;
use crate::sync::link::pending::MAX_AGE_MS;
use crate::sync::link::resume_join::{self, ResumeJoin};
use crate::sync::link::resume_loop::{self, Ended, Pause, Resumer, Tried};
use crate::sync::link::resume_record::{self, ResumeRecord};
use crate::sync::link::status::LinkProgress;
use crate::sync::wire::LINK_RESUME_ALPN;

/// How long a dial may take before the try counts as lost.
const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
/// The code the main device closes a connection with that it refuses (`resume_protocol`).
const REFUSED: u32 = 1;
/// A temporary throttle rejection from the main device; retry it without counting a refusal.
const THROTTLED: u32 = 2;

/// Whether a link that ended with `error` is paused rather than over: the connection broke or went
/// quiet, as opposed to a decision of the main device, a proof that did not check or a failure of
/// this device's own storage.
pub(super) fn is_a_break(error: &LinkError) -> bool {
    matches!(error, LinkError::Wire(_) | LinkError::TimedOut)
}

/// The record this vault continues from, if the first exchange got as far as the plan.
pub(super) fn record_of(db: &haex_crdt::Database) -> haex_crdt::Result<Option<ResumeRecord>> {
    query::read(db, |r| resume_record::load(r))
}

/// The servers the link was started with; `None` for a record without them, and when they cannot
/// be read, so the link is still continued with the built-in ones.
pub(super) fn servers_of(db: &haex_crdt::Database) -> Option<crate::sync::servers::ServerConfig> {
    query::read(db, |r| resume_record::servers(r)).unwrap_or_else(|error| {
        log::warn!("sync: could not read the servers of the paused link: {error}");
        None
    })
}

/// Waits in the paused state and tries to continue until the link is over. `Ok` when it was
/// continued to its end (the vault is complete, as after an uninterrupted link).
// The join's own state, the cancel token and what a try needs: each is a separate thing the
// caller owns, so they are passed as they are.
#[allow(clippy::too_many_arguments)]
pub(super) async fn continue_link(
    this: &LinkJoin,
    emit: &Emit,
    cancel: &CancellationToken,
    replica: &Arc<Replica>,
    keys: &crate::sync::keys::DeviceKeys,
    config: &JoinConfig,
    endpoint: &Endpoint,
    record: ResumeRecord,
) -> Result<(), LinkFailure> {
    let started_at = record.started_at;
    let remote_id = crate::sync::keys::hex(&record.host_endpoint);
    let mut resumer = Dialing {
        this,
        emit,
        cancel,
        keys,
        config,
        endpoint,
        record,
        remote_id,
        replica: Arc::clone(replica),
    };
    match resume_loop::run(&mut resumer, started_at, &this.resume_now, cancel).await {
        Ok(()) => Ok(()),
        Err(Ended::Failed(failure)) => Err(failure),
        Err(Ended::Cancelled) => Err(failure_of(&LinkError::Aborted(AbortReason::Cancelled))),
    }
}

/// What the interface shows for a paused link whose record is `record`.
pub(super) fn paused_state(record: &ResumeRecord, reconnecting: bool) -> LinkJoinState {
    LinkJoinState::Paused {
        progress: LinkProgress {
            done: record.done.min(record.total),
            total: record.total,
        },
        reconnecting,
        remote_id: crate::sync::keys::hex(&record.host_endpoint),
    }
}

/// The real tries: a dial of the main device and the exchange on it.
struct Dialing<'a> {
    this: &'a LinkJoin,
    emit: &'a Emit,
    cancel: &'a CancellationToken,
    keys: &'a crate::sync::keys::DeviceKeys,
    config: &'a JoinConfig,
    endpoint: &'a Endpoint,
    record: ResumeRecord,
    remote_id: String,
    replica: Arc<Replica>,
}

impl Dialing<'_> {
    /// Where the main device was last seen, with the iroh-Relays this join knows besides.
    fn address(&self) -> Option<EndpointAddr> {
        let mut addr = postcard::from_bytes::<EndpointAddr>(&self.record.host_addr)
            .ok()
            .filter(|addr| addr.id.as_bytes() == &self.record.host_endpoint)
            .or_else(|| {
                iroh::EndpointId::from_bytes(&self.record.host_endpoint)
                    .ok()
                    .map(EndpointAddr::new)
            })?;
        for url in self.config.relay_mode.relay_map().urls::<Vec<RelayUrl>>() {
            addr = addr.with_relay_url(url);
        }
        Some(addr)
    }

    /// The record as it is stored now: what the person is shown.
    fn stored(&self) -> ResumeRecord {
        query::read(self.replica.db(), |r| resume_record::load(r))
            .ok()
            .flatten()
            .unwrap_or_else(|| self.record.clone())
    }

    fn state(&self, reconnecting: bool) -> LinkJoinState {
        paused_state(&self.stored(), reconnecting)
    }
}

impl Resumer for Dialing<'_> {
    async fn attempt(&mut self) -> Tried {
        let Some(addr) = self.address() else {
            return Tried::CannotContinue;
        };
        let dialed =
            tokio::time::timeout(DIAL_TIMEOUT, self.endpoint.connect(addr, LINK_RESUME_ALPN)).await;
        let Ok(Ok(connection)) = dialed else {
            return Tried::Lost {
                reached_proof: false,
            };
        };
        let remote = *connection.remote_id().as_bytes();
        let reached = std::sync::atomic::AtomicBool::new(false);
        let mut timings = LinkTimings::default();
        let started = std::time::Instant::now();
        let record = self.stored();
        let joining = ResumeJoin {
            replica: &self.replica,
            keys: self.keys,
            record: &record,
            now_ms: now_ms(),
            reached_proof: &reached,
        };
        let on_stage = |stage: Stage| {
            if let Stage::Transferring { progress } = stage {
                self.this.update(
                    self.emit,
                    LinkJoinState::Transferring {
                        progress,
                        remote_id: self.remote_id.clone(),
                    },
                );
            }
        };
        let run = async {
            let (mut send, mut recv) = connection
                .open_bi()
                .await
                .map_err(|_| LinkError::TimedOut)?;
            resume_join::run(
                &mut send,
                &mut recv,
                remote,
                &joining,
                on_stage,
                &mut timings,
            )
            .await
        };
        let result = tokio::select! {
            biased;
            _ = self.cancel.cancelled() => Err(LinkError::Aborted(AbortReason::Cancelled)),
            result = run => result,
        };
        let proof = reached.load(std::sync::atomic::Ordering::SeqCst);
        let refused_by_close = !proof
            && matches!(
                connection.close_reason(),
                Some(ConnectionError::ApplicationClosed(close)) if close.error_code == VarInt::from(REFUSED)
            );
        let throttled_by_close = !proof
            && matches!(
                connection.close_reason(),
                Some(ConnectionError::ApplicationClosed(close)) if close.error_code == VarInt::from(THROTTLED)
            );
        let ended = if result.is_ok() {
            PathOutcome::Linked
        } else {
            PathOutcome::Failed
        };
        log::info!(
            "{}",
            timings.line(
                "resuming, joining",
                ended,
                started.elapsed(),
                &Default::default()
            )
        );
        match result {
            Ok(_) => {
                wait_for_close(&connection, self.cancel).await;
                Tried::Linked
            }
            Err(error) => {
                log::info!("sync: continuing the link did not work: {error}");
                connection.close(0u32.into(), b"ended");
                if throttled_by_close {
                    return Tried::Lost {
                        reached_proof: proof,
                    };
                }
                match error {
                    LinkError::Refused | LinkError::BadProof => Tried::Refused,
                    _ if refused_by_close => Tried::Refused,
                    LinkError::Aborted(AbortReason::Cancelled) => Tried::Lost {
                        reached_proof: proof,
                    },
                    LinkError::Aborted(_) | LinkError::Incompatible | LinkError::Protocol(_) => {
                        Tried::CannotContinue
                    }
                    ref error if is_a_break(error) => Tried::Lost {
                        reached_proof: proof,
                    },
                    // The storage of this device, or a page that does not check: not the
                    // connection, so not a pause either.
                    _ => Tried::Failed(failure_of(&error)),
                }
            }
        }
    }

    fn count_refusal(&mut self) -> Result<u32, LinkFailure> {
        // Done on a thread of its own by the caller's runtime: a short write.
        let replica = Arc::clone(&self.replica);
        replica
            .db()
            .write(resume_record::count_refusal)
            .map_err(|error| {
                log::error!("sync: could not store a refused link attempt: {error}");
                LinkFailure::CannotContinue
            })
    }

    fn reset_refusals(&mut self) -> Result<(), LinkFailure> {
        self.replica
            .db()
            .write(resume_record::reset_refusals)
            .map_err(|error| {
                log::error!("sync: could not reset refused link attempts: {error}");
                LinkFailure::CannotContinue
            })
    }

    fn paused(&mut self, state: Pause) {
        let state = self.state(state == Pause::Reconnecting);
        self.this.update(self.emit, state);
    }

    fn now_ms(&self) -> u64 {
        now_ms().min(u64::MAX - MAX_AGE_MS as u64)
    }
}

#[cfg(test)]
#[path = "join_resume_tests.rs"]
mod tests;
