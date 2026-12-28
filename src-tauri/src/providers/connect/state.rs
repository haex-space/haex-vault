//! The sign-ins that are under way (spec 128 research R1): one per vendor, each with the account it
//! is for. A second one of a vendor is refused until the first has ended or was cancelled.

use std::collections::HashMap;
use std::sync::Mutex;

use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::adapters::cli_delegate::connect_claude::ClaudeConnectSession;
use crate::adapters::cli_delegate::DelegateVendor;
use crate::error::{HaexError, Result};
use crate::locks::lock_or_recover;

/// The account a sign-in is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInTarget {
    /// A further account; its row is written when the credential has arrived.
    New { name: String },
    /// An account that exists.
    Existing(Uuid),
}

struct Running {
    id: Uuid,
    target: SignInTarget,
    cancel: CancellationToken,
    /// The credential is being written down: the sign-in can no longer be cancelled, and a sign-out
    /// of its account waits for it.
    writing: bool,
}

/// Holds the open sign-ins between `connect_cli_delegate`, `submit_cli_delegate_code`,
/// `cancel_cli_delegate_connect` and the background watcher of a Claude Code sign-in.
///
/// `pending_claude` is `pub(in super::super)` so `connect_tests` can seed and inspect it directly with
/// a `ClaudeConnectSession` test double, without a real PTY or `claude` process.
#[derive(Default)]
pub struct DelegateConnectState {
    pub(in super::super) pending_claude: AsyncMutex<Option<ClaudeConnectSession>>,
    running: Mutex<HashMap<&'static str, Running>>,
}

/// Ends its sign-in when it goes out of scope, unless it was [`SignInSlot::keep`]t: whatever way
/// a command returns or is dropped, the vendor is free again.
pub(in super::super) struct SignInSlot<'a> {
    state: &'a DelegateConnectState,
    vendor: DelegateVendor,
    pub(in super::super) id: Uuid,
    pub(in super::super) cancel: CancellationToken,
    keep: bool,
}

impl SignInSlot<'_> {
    /// Leaves the sign-in open: a later call ends it with [`DelegateConnectState::finish`].
    pub(in super::super) fn keep(mut self) -> Uuid {
        self.keep = true;
        self.id
    }
}

impl Drop for SignInSlot<'_> {
    fn drop(&mut self) {
        if !self.keep {
            self.state.finish(self.vendor, self.id);
        }
    }
}

impl DelegateConnectState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a sign-in of `vendor` for `target`.
    pub(in super::super) fn begin(
        &self,
        vendor: DelegateVendor,
        target: SignInTarget,
    ) -> Result<SignInSlot<'_>> {
        let id = Uuid::new_v4();
        let cancel = CancellationToken::new();
        let mut running = lock_or_recover(&self.running);
        if running.contains_key(vendor.as_str()) {
            return Err(HaexError::InvalidInput {
                reason: format!("delegate.signin_running: {}", vendor.as_str()),
            });
        }
        running.insert(
            vendor.as_str(),
            Running {
                id,
                target,
                cancel: cancel.clone(),
                writing: false,
            },
        );
        drop(running);
        Ok(SignInSlot {
            state: self,
            vendor,
            id,
            cancel,
            keep: false,
        })
    }

    /// The id of the open sign-in of `vendor`, if there is one.
    pub(in super::super) fn current(&self, vendor: DelegateVendor) -> Option<Uuid> {
        lock_or_recover(&self.running)
            .get(vendor.as_str())
            .map(|running| running.id)
    }

    /// Marks the sign-in `id` as writing its credential and returns its target; `None` when it was
    /// cancelled, so nothing is written.
    pub(in super::super) fn begin_writing(
        &self,
        vendor: DelegateVendor,
        id: Uuid,
    ) -> Option<SignInTarget> {
        let mut running = lock_or_recover(&self.running);
        let found = running
            .get_mut(vendor.as_str())
            .filter(|running| running.id == id)?;
        found.writing = true;
        Some(found.target.clone())
    }

    /// Ends the sign-in `id`; a newer one of the vendor stays.
    pub(in super::super) fn finish(&self, vendor: DelegateVendor, id: Uuid) {
        let mut running = lock_or_recover(&self.running);
        if running.get(vendor.as_str()).is_some_and(|r| r.id == id) {
            running.remove(vendor.as_str());
        }
    }

    /// Cancels the open sign-in of `vendor`, unless it is already writing its credential. Says
    /// whether one was cancelled.
    pub(in super::super) fn cancel(&self, vendor: DelegateVendor) -> bool {
        let mut running = lock_or_recover(&self.running);
        if running.get(vendor.as_str()).is_some_and(|r| !r.writing) {
            if let Some(cancelled) = running.remove(vendor.as_str()) {
                cancelled.cancel.cancel();
                return true;
            }
        }
        false
    }

    /// Whether a sign-in for the account `id` is waiting for the person or writing its credential.
    pub(crate) fn is_connecting(&self, id: Uuid) -> bool {
        lock_or_recover(&self.running)
            .values()
            .any(|running| running.target == SignInTarget::Existing(id))
    }
}
