//! A storage dialog of an extension in the register of [`crate::consent`] (spec 126 T020).

use std::sync::Arc;

use super::{DialogKind, StorageAnswer};
use crate::consent::{self, Asker, ConsentKind, Effect, Facts, Lasts, Missing, OpenTicket};
use crate::extensions::bridge::dispatch::CallContext;

fn facts(kind: DialogKind, extension_name: &str, storage_name: Option<String>) -> Facts {
    let effect = match kind {
        DialogKind::Test => Effect::Reversible,
        DialogKind::Add | DialogKind::Update | DialogKind::Remove => Effect::ForGood,
    };
    let mut facts = Facts::new(
        ConsentKind::ExtensionStorage,
        Asker::Claimed(extension_name.to_owned()),
        Lasts::Once,
        effect,
    );
    facts.action = Some(kind.as_str().to_owned());
    facts.target = storage_name;
    facts.writes = !matches!(kind, DialogKind::Test);
    facts
}

/// A new or changed storage needs a connection or credentials, which only the window has.
fn missing(kind: DialogKind) -> Option<Missing> {
    match kind {
        DialogKind::Add | DialogKind::Update => Some(Missing::Choice),
        DialogKind::Test | DialogKind::Remove => None,
    }
}

/// Enters the dialog `request_id` while its call waits for an answer.
pub(super) fn enter(
    ctx: &CallContext,
    request_id: &str,
    kind: DialogKind,
    extension_name: &str,
    storage_name: Option<String>,
) -> OpenTicket {
    let (host, id) = (Arc::downgrade(&ctx.host), request_id.to_owned());
    consent::register().enter(
        request_id,
        facts(kind, extension_name, storage_name),
        missing(kind),
        Box::new(move |yes| {
            let Some(host) = host.upgrade() else {
                return false;
            };
            if !host.storage.is_open(&id) {
                return false;
            }
            let answer = if yes {
                StorageAnswer::Confirm {
                    connection_id: None,
                    credentials: None,
                    name: None,
                    bucket: None,
                    create_folder: false,
                    host_key: None,
                }
            } else {
                StorageAnswer::Cancel
            };
            // Without credentials there is no test whose result would come back.
            let _ = host.storage.resolve(&id, answer);
            true
        }),
    )
}

#[cfg(test)]
#[path = "remote_storage_dialog_consent_tests.rs"]
mod tests;
