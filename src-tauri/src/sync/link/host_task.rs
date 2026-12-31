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

use crate::error::HaexError;
use crate::locks::lock_or_recover;
use crate::storage::query;
use crate::sync::keys;
use crate::sync::link::code::{LinkCode, CODE_LIFETIME};
use crate::sync::link::host::{Decision, Outcome};
use crate::sync::link::status::{LinkCodeInfo, LinkProgress, LinkingStatus};
use crate::sync::link::text;
use crate::sync::registry::SyncRuntime;
use crate::sync::servers;

mod code_session;
mod link_consent;
mod slot;

use code_session::drive;
use slot::{Shared, Slot};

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
        let link_id = crate::sync::keys::hex(&link_id);
        let mut slot = self.shared.slot();
        // One continued link is shown at a time: the first keeps the place until it ends.
        match &*slot {
            Slot::Idle => {}
            Slot::Continuing { link_id: shown, .. } if *shown == link_id => {}
            _ => return,
        }
        *slot = Slot::Continuing {
            name,
            link_id,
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
            let mut next = lock_or_recover(&self.shared.next_id);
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
            Slot::Awaiting {
                decide, question, ..
            } => match decide.take() {
                Some(tx) => {
                    *question = None;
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
