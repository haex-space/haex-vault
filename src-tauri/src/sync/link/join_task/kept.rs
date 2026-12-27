//! The passphrase of a link's vault, kept from the start of the link until the vault is open
//! (spec 127, FR-019, FR-020, research R14): the finished vault is closed and opened again like any
//! other, and the person must not enter the passphrase a second time for that.

use std::sync::{Arc, Mutex};

use super::{lock_or_recover, LinkJoin, LinkJoinState, Passphrase};

/// Holds at most one passphrase, in memory only; [`Passphrase`] erases itself with the last user.
#[derive(Clone, Default)]
pub(super) struct KeptPassphrase(Arc<Mutex<Option<Arc<Passphrase>>>>);

impl KeptPassphrase {
    pub(super) fn keep(&self, passphrase: Arc<Passphrase>) {
        *lock_or_recover(&self.0) = Some(passphrase);
    }

    pub(super) fn forget(&self) {
        self.take();
    }

    fn take(&self) -> Option<Arc<Passphrase>> {
        lock_or_recover(&self.0).take()
    }
}

impl LinkJoin {
    /// The name and the passphrase of the vault whose link has finished, once. `None` while a link
    /// runs, after a failed one, and when the passphrase was taken or forgotten already.
    pub fn take_finished(&self) -> Option<(String, Arc<Passphrase>)> {
        // Held until the passphrase is out: a link started in between would replace it, and the
        // name of this vault would go with the passphrase of the next one.
        let slot = self.slot();
        let Some(LinkJoinState::Done { vault_name }) = slot.as_ref().map(|r| &r.state) else {
            return None;
        };
        Some((vault_name.clone(), self.kept.take()?))
    }

    /// Erases the passphrase of a finished link nobody opened: a vault is open now.
    pub fn forget_passphrase(&self) {
        self.kept.forget();
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
