//! The main device's side of continuing a link after a break (spec 106, research R4 to R6,
//! contracts/wire.md `haex-link-resume/2`).
//!
//! The new device dials the main device, proves with the session secret of the first exchange
//! that it is the device the record names, and says what its vault holds. The main device sends
//! exactly what is missing (`serve_pull` from that vector) and then the `Transfer`, as in the
//! first exchange; the page loop is the same function. Everything that does not check ends with
//! [`LinkError::Refused`], and the caller closes the connection without a message, so a stranger
//! learns nothing about which links exist (research R8).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::storage::query;
use crate::sync::device_list;
use crate::sync::handshake::local_schema;
use crate::sync::keys::{self, DeviceKeys};
use crate::sync::link::code::{
    resume_mac_host, vector_hash, verify_resume_mac_new, ResumeAccept, ResumeHello,
};
use crate::sync::link::error::LinkError;
use crate::sync::link::host::{
    publish, send_snapshot, store_plan_done, transfer_message, SendSnapshotOptions,
};
use crate::sync::link::path_log::LinkTimings;
use crate::sync::link::pending::{self, Pending};
use crate::sync::link::status::LinkProgress;
use crate::sync::link::wire::{read_message, LinkMessage};
use crate::sync::outbound::serve_pull;
use crate::sync::replica::Replica;
use crate::sync::wire::{write_value, HANDSHAKE_FRAME_LIMIT};

/// What the main device needs to serve continuations.
pub struct ResumeHost {
    pub replica: Arc<Replica>,
    pub keys: DeviceKeys,
    pub vault: [u8; 32],
    /// The links a continuation runs for now: at most one each (contracts/wire.md).
    pub(super) running: Mutex<HashSet<[u8; 32]>>,
    running_cancel: Mutex<HashMap<[u8; 32], RunControl>>,
    cancelling: Mutex<HashSet<[u8; 32]>>,
    /// How many hellos got as far as the MAC check, for the tests of the throttle in front.
    #[cfg(test)]
    pub(super) macs_checked: std::sync::atomic::AtomicUsize,
}

/// How far a continued transfer has come, for the main device's status: the new device's name when
/// the record has one, and progress counted over every attempt of the link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeProgress {
    pub link_id: [u8; 32],
    pub name: Option<String>,
    pub progress: LinkProgress,
}

/// A link that was continued to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resumed {
    pub link_id: [u8; 32],
    pub name: Option<String>,
}

/// Holds the right to run the continuation of one link; gives it back when dropped.
struct RunGuard<'a> {
    running: &'a Mutex<HashSet<[u8; 32]>>,
    running_cancel: &'a Mutex<HashMap<[u8; 32], RunControl>>,
    link_id: [u8; 32],
    cancel: CancellationToken,
    done: Arc<Notify>,
}

#[derive(Clone)]
struct RunControl {
    cancel: CancellationToken,
    done: Arc<Notify>,
}

impl<'a> RunGuard<'a> {
    fn acquire(
        running: &'a Mutex<HashSet<[u8; 32]>>,
        running_cancel: &'a Mutex<HashMap<[u8; 32], RunControl>>,
        cancelling: &Mutex<HashSet<[u8; 32]>>,
        link_id: [u8; 32],
    ) -> Option<Self> {
        let mut set = running.lock().unwrap_or_else(PoisonError::into_inner);
        if cancelling
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&link_id)
        {
            return None;
        }
        // Not `then_some`: that builds the guard even when the link is taken, and dropping it
        // would then free the running one's place (and lock the set a second time).
        // The visible status slot can represent one continued link. Do not let a second link
        // replace it and later clear the first link's status when its attempt ends.
        if set.is_empty() && set.insert(link_id) {
            let control = RunControl {
                cancel: CancellationToken::new(),
                done: Arc::new(Notify::new()),
            };
            running_cancel
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(link_id, control.clone());
            Some(Self {
                running,
                running_cancel,
                link_id,
                cancel: control.cancel,
                done: control.done,
            })
        } else {
            None
        }
    }
}

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.remove(&self.link_id);
        self.running_cancel
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.link_id);
        drop(running);
        self.done.notify_waiters();
    }
}

/// Prevents a new continuation until the cancelled link record has been removed.
pub struct CancelGuard<'a> {
    host: &'a ResumeHost,
    link_id: [u8; 32],
}

impl Drop for CancelGuard<'_> {
    fn drop(&mut self) {
        self.host
            .cancelling
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.link_id);
    }
}

impl ResumeHost {
    pub fn new(replica: Arc<Replica>, keys: DeviceKeys, vault: [u8; 32]) -> Self {
        Self {
            replica,
            keys,
            vault,
            running: Mutex::new(HashSet::new()),
            running_cancel: Mutex::new(HashMap::new()),
            cancelling: Mutex::new(HashSet::new()),
            #[cfg(test)]
            macs_checked: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// Whether a continuation of `link_id` runs now.
    pub fn is_running(&self, link_id: &[u8; 32]) -> bool {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(link_id)
    }

    /// Blocks new continuations and stops any active one before its paused record is removed.
    pub async fn block_and_stop(&self, link_id: &[u8; 32]) -> CancelGuard<'_> {
        let control = {
            // Admission and cancellation share the running lock. A continuation cannot pass its
            // cancellation check and enter `running_cancel` after this operation sees no control.
            let _running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
            self.cancelling
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(*link_id);
            self.running_cancel
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(link_id)
                .cloned()
        };
        if let Some(control) = control {
            control.cancel.cancel();
            loop {
                let notified = control.done.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if !self.is_running(link_id) {
                    break;
                }
                notified.await;
            }
        }
        CancelGuard {
            host: self,
            link_id: *link_id,
        }
    }

    /// Serves one continuation on `send`/`recv`, the stream of a connection from the endpoint
    /// `remote_endpoint`. `on_progress` learns how far the link has come, counted over all its
    /// attempts. `timings` collects what the pages cost (FR-009).
    pub async fn serve<W, R>(
        &self,
        send: &mut W,
        recv: &mut R,
        remote_endpoint: [u8; 32],
        now_ms: u64,
        mut on_progress: impl FnMut(ResumeProgress),
        timings: &mut LinkTimings,
    ) -> Result<Resumed, LinkError>
    where
        W: AsyncWrite + Unpin + Send,
        R: AsyncRead + Unpin + Send,
    {
        // Anything that is not a valid hello from the right device is one outcome (research R8).
        let LinkMessage::ResumeHello {
            link_id,
            nonce_n,
            vector,
            schema,
            mac_n,
        } = read_message(recv, HANDSHAKE_FRAME_LIMIT)
            .await
            .map_err(|_| LinkError::Refused)?
        else {
            return Err(LinkError::Refused);
        };
        let record = self
            .paused_record(&link_id, remote_endpoint, now_ms)
            .await?
            .ok_or(LinkError::Refused)?;
        let hello = ResumeHello {
            link_id,
            nonce_n,
            endpoint_n: remote_endpoint,
            endpoint_h: self.keys.endpoint_id,
            vector_hash: vector_hash(&vector),
            schema,
        };
        #[cfg(test)]
        self.macs_checked
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if !verify_resume_mac_new(&record.resume_secret, &hello, &mac_n) {
            return Err(LinkError::Refused);
        }
        if schema != local_schema() {
            return Err(LinkError::Incompatible);
        }
        let _running = RunGuard::acquire(
            &self.running,
            &self.running_cancel,
            &self.cancelling,
            link_id,
        )
        .ok_or(LinkError::Refused)?;

        // Cancellation may have removed the record after the first read and MAC check. Re-read
        // it once this continuation owns the running slot, and authenticate against that record.
        let record = self
            .paused_record(&link_id, remote_endpoint, now_ms)
            .await?
            .ok_or(LinkError::Refused)?;
        if !verify_resume_mac_new(&record.resume_secret, &hello, &mac_n) {
            return Err(LinkError::Refused);
        }
        if schema != local_schema() {
            return Err(LinkError::Incompatible);
        }

        let replica = Arc::clone(&self.replica);
        let mut outbox = tokio::task::spawn_blocking(move || serve_pull(&replica, &vector))
            .await?
            .map_err(LinkError::Crdt)?;
        let remaining = outbox.remaining_size();
        // What was sent before this connection, and the total over every attempt: it only ever
        // grows, so progress neither falls back nor passes the total when the data grew while
        // the link was paused (FR-019).
        let total = record
            .plan_total
            .unwrap_or(0)
            .max(record.plan_done.unwrap_or(0) + remaining);
        // What the new device holds is the total less what is still to come; a page it stored
        // whose confirmation was lost with the connection counts as done, so progress ends at
        // the total and does not fall back below what was shown.
        let before = total - remaining;
        self.write(move |tx| pending::set_plan_total(tx, &link_id, total))
            .await?;

        let accept = ResumeAccept {
            link_id,
            nonce_n,
            nonce_h: *keys::random_bytes::<32>(),
            endpoint_n: remote_endpoint,
            endpoint_h: self.keys.endpoint_id,
            total_remaining: remaining,
            schema: local_schema(),
        };
        let mac_h = resume_mac_host(&record.resume_secret, &accept);
        write_value(
            send,
            &LinkMessage::ResumeAccept {
                nonce_h: accept.nonce_h,
                total_remaining: remaining,
                schema: accept.schema,
                mac_h,
            },
            HANDSHAKE_FRAME_LIMIT,
        )
        .await?;
        tokio::select! {
            biased;
            _ = _running.cancel.cancelled() => return Err(LinkError::Refused),
            result = super::trust::send_trust(send, &self.replica) => result?,
        }

        let transfer = transfer_message(&self.replica, &self.keys, self.vault, &record).await?;
        let name = record.peer_name.clone();
        let replica = Arc::clone(&self.replica);
        let shown = |connection: LinkProgress| LinkProgress {
            done: before + connection.done,
            total,
        };
        on_progress(ResumeProgress {
            link_id,
            name: name.clone(),
            progress: shown(LinkProgress {
                done: 0,
                total: remaining,
            }),
        });
        let mut report_progress = |_: [u8; 32], connection: LinkProgress| {
            let progress = shown(connection);
            // Only ever grows, so a repeated or late value changes nothing.
            store_plan_done(&replica, &link_id, progress.done);
            on_progress(ResumeProgress {
                link_id,
                name: name.clone(),
                progress,
            });
        };
        let reply = tokio::select! {
            biased;
            _ = _running.cancel.cancelled() => return Err(LinkError::Refused),
            reply = send_snapshot(
                send,
                recv,
                &mut outbox,
                &transfer,
                LinkProgress { done: 0, total: remaining },
                &mut report_progress,
                SendSnapshotOptions {
                    timings,
                    first_exchange: false,
                },
            ) => reply?,
        };
        match reply {
            LinkMessage::Done { link_id: done } if done == link_id => {}
            LinkMessage::Abort { reason } => return Err(LinkError::Aborted(reason)),
            _ => return Err(LinkError::Protocol("expected Done for this link")),
        }
        if !publish(&self.replica, &self.keys, self.vault, &link_id).await? {
            return Err(LinkError::Refused);
        }
        Ok(Resumed {
            link_id,
            name: record.peer_name,
        })
    }

    /// The paused record of `link_id` when `remote_endpoint` is the endpoint its new device was
    /// listed with; `None` for any other case.
    async fn paused_record(
        &self,
        link_id: &[u8; 32],
        remote_endpoint: [u8; 32],
        now_ms: u64,
    ) -> Result<Option<Pending>, LinkError> {
        let (replica, vault, link_id) = (Arc::clone(&self.replica), self.vault, *link_id);
        let now = i64::try_from(now_ms).unwrap_or(i64::MAX);
        let found = tokio::task::spawn_blocking(move || {
            query::read(replica.db(), |r| {
                Ok(pending::load_paused(r, now)?
                    .into_iter()
                    .find(|record| record.link_id == link_id))
            })
        })
        .await??;
        Ok(found.filter(|record| {
            device_list::check_pushed(&record.list_payload, &record.list_signature, &vault)
                .ok()
                .and_then(|signed| {
                    signed
                        .list
                        .device(&record.peer_device)
                        .map(|device| device.endpoint_id)
                })
                == Some(remote_endpoint)
        }))
    }

    /// Runs `write` in a transaction off the async threads.
    async fn write(
        &self,
        write: impl FnOnce(&mut haex_crdt::CrdtTransaction<'_>) -> haex_crdt::Result<()>
            + Send
            + 'static,
    ) -> Result<(), LinkError> {
        let replica = Arc::clone(&self.replica);
        tokio::task::spawn_blocking(move || replica.db().write(write)).await??;
        Ok(())
    }
}
