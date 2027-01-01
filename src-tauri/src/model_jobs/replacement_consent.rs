//! The question for another model in the register of [`crate::consent`] (spec 126 T020).

use std::sync::{Arc, Mutex};

use super::{ModelReplacementRequest, Pending};
use crate::consent::{self, Asker, ConsentKind, Effect, Facts, Lasts, Missing, OpenTicket};
use crate::locks::lock_or_recover;

/// Enters the question. Which model has to be chosen, so only a no is enough here.
pub(super) fn enter(
    pending: &Arc<Mutex<Pending>>,
    request: &ModelReplacementRequest,
) -> OpenTicket {
    let mut facts = Facts::new(
        ConsentKind::ModelReplacement,
        Asker::Claimed(request.display_name.clone()),
        // The chosen model stays allowed for the extension.
        Lasts::Always,
        Effect::ForGood,
    );
    facts.target = Some(request.failed_model.clone());
    let (pending, id) = (Arc::downgrade(pending), request.request_id.clone());
    consent::register().enter(
        &request.request_id,
        facts,
        Some(Missing::Choice),
        Box::new(move |yes| {
            // The register offers no yes without the choice.
            !yes && pending.upgrade().is_some_and(|pending| {
                let sender = lock_or_recover(&pending).remove(&id);
                sender.is_some_and(|sender| sender.send(None).is_ok())
            })
        }),
    )
}

#[cfg(test)]
#[path = "replacement_consent_tests.rs"]
mod tests;
