//! An invitation of a contact in the register of [`crate::consent`] (spec 126 T020).

use std::sync::Arc;

use super::{Answered, PromptInfo};
use crate::consent::{self, Asker, ConsentKind, Effect, Facts, Lasts, OpenTicket};
use crate::extensions::host::ExtensionHost;

/// What the user is asked, from what the prompt shows.
fn facts(info: &PromptInfo) -> Facts {
    let mut facts = Facts::new(
        ConsentKind::PeerInvitation,
        Asker::Contact(info.contact_name.clone()),
        Lasts::Session,
        // What goes through the channel cannot be taken back.
        Effect::ForGood,
    );
    facts.target = Some(info.extension_name.clone());
    facts
}

/// Enters the invitation `info`; a yes or a no there is the prompt's answer.
pub(super) fn enter(host: &Arc<ExtensionHost>, info: &PromptInfo) -> OpenTicket {
    let invite = info.invite;
    let host = Arc::downgrade(host);
    consent::register().enter(
        &invite.to_string(),
        facts(info),
        None,
        Box::new(move |yes| {
            host.upgrade()
                .is_some_and(|host| host.peers.answer_invitation(invite, yes) == Answered::Open)
        }),
    )
}

#[cfg(test)]
#[path = "invitation_consent_tests.rs"]
mod tests;
