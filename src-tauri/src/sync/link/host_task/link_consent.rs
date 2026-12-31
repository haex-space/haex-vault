//! A new device that proved the code, in the register of [`crate::consent`] (spec 126 T020).

use std::sync::Arc;

use super::{Decision, Shared, Slot};
use crate::consent::{self, Asker, ConsentKind, Effect, Facts, Lasts, Missing};

/// Enters the question for the device `name` of code `id`. Whether it becomes a main device has
/// to be chosen, so a plain yes is not enough.
pub(super) fn enter(shared: &Arc<Shared>, id: u64, name: &str, remote_id: &str) {
    let mut facts = Facts::new(
        ConsentKind::DeviceLink,
        Asker::Claimed(name.to_owned()),
        Lasts::Always,
        // The device gets the whole vault.
        Effect::ForGood,
    );
    facts.target = Some(name.to_owned());
    let weak = Arc::downgrade(shared);
    let ticket = consent::register().enter(
        &format!("link:{remote_id}"),
        facts,
        Some(Missing::Choice),
        Box::new(move |yes| {
            let Some(shared) = weak.upgrade() else {
                return false;
            };
            // The register offers no yes without the choice.
            !yes && reject(&shared, id)
        }),
    );
    shared.asked(id, ticket);
}

/// The user's no for code `id`; `false` when it was answered before.
fn reject(shared: &Shared, id: u64) -> bool {
    let (sender, ticket) = match &mut *shared.slot() {
        Slot::Awaiting {
            id: live,
            decide,
            question,
            ..
        } if *live == id => (decide.take(), question.take()),
        _ => return false,
    };
    // Outside the slot's lock: closing tells the window.
    drop(ticket);
    sender.is_some_and(|sender| sender.send(Decision::Reject).is_ok())
}

#[cfg(test)]
#[path = "link_consent_tests.rs"]
mod tests;
