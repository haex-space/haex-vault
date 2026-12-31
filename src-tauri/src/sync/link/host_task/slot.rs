//! Where the live code stands and the shared state that guards it and announces its changes.

use super::{Emit, ANNOUNCE_BYTES};
use crate::consent::OpenTicket;
use crate::locks::lock_or_recover;
use crate::sync::link::host::Decision;
use crate::sync::link::status::{LinkProgress, LinkingStage, LinkingStatus};
use std::sync::Mutex;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// Where the live code stands.
pub(super) enum Slot {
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
        /// The question in the consent register, while nobody answered.
        question: Option<OpenTicket>,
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
    pub(super) fn status(&self) -> Option<LinkingStatus> {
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

pub(super) struct Shared {
    pub(super) slot: Mutex<Slot>,
    pub(super) next_id: Mutex<u64>,
    pub(super) emit: Emit,
}

impl Shared {
    /// Locks the live code slot, recovering its contents if the mutex is poisoned.
    pub(super) fn slot(&self) -> std::sync::MutexGuard<'_, Slot> {
        lock_or_recover(&self.slot)
    }

    /// Puts `next` in the slot, cancelling the code it replaces.
    pub(super) fn replace(&self, next: Slot) {
        let old = std::mem::replace(&mut *self.slot(), next);
        match old {
            Slot::CodeShown { cancel, .. } | Slot::Awaiting { cancel, .. } => cancel.cancel(),
            Slot::Idle | Slot::Continuing { .. } => {}
        }
    }

    /// Emits the current link status, or `None` when the host is idle.
    pub(super) fn announce(&self) {
        let status = self.slot().status();
        (self.emit)(status);
    }

    /// Back to idle when `id` is still the live code.
    pub(super) fn finish(&self, id: u64) {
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
    pub(super) fn awaiting(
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
                    question: None,
                };
                drop(slot);
                self.announce();
            }
        }
    }

    /// Keeps `question` open while the device of code `id` waits for an answer.
    pub(super) fn asked(&self, id: u64, ticket: OpenTicket) {
        let mut slot = self.slot();
        if let Slot::Awaiting {
            id: live,
            decide: Some(_),
            question,
            ..
        } = &mut *slot
        {
            if *live == id {
                *question = Some(ticket);
            }
        }
    }

    pub(super) fn transferred_with_id(&self, id: u64, link_id: [u8; 32], progress: LinkProgress) {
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

#[cfg(test)]
#[path = "slot_test_support.rs"]
mod test_support;
