//! A permission question of an extension in the register of [`crate::consent`] (spec 126 T020).
//!
//! The question is state of the host, not a waiting call, so its entry stays beside it there and
//! closes when it is answered, cancelled or no frame waits for it any more.

use std::sync::Arc;

use serde_json::json;

use super::dispatch::CallContext;
use super::permissions::PERMISSION_REQUEST_CANCELLED;
use crate::consent::{self, Asker, ConsentKind, Effect, Facts, Lasts, Missing};
use crate::extensions::commands::permissions::{apply, PermissionResolveArgs};
use crate::extensions::permissions::prompts::{PermissionDecision, PermissionRequestEvent};
use crate::passwords::clock::unix_millis;

/// What the user is asked, from what the window is shown.
fn facts(event: &PermissionRequestEvent) -> Facts {
    let effect = if event.action == "read" {
        Effect::Reversible
    } else {
        Effect::ForGood
    };
    let mut facts = Facts::new(
        ConsentKind::ExtensionPermission,
        Asker::Claimed(event.display_name.clone()),
        // A yes through the register is held, never remembered (see `enter`).
        Lasts::Session,
        effect,
    );
    facts.action = Some(format!("{}.{}", event.kind, event.action));
    facts.target = Some(match &event.encrypted_folder {
        Some(folder) => format!("{} ({})", folder.folder_name, folder.storage_name),
        None => event.target.clone(),
    });
    facts.writes = matches!(event.action.as_str(), "write" | "readWrite");
    facts.to = event
        .destination
        .iter()
        .map(|d| d.provider.clone())
        .collect();
    facts
}

/// What a plain yes lacks.
fn missing(event: &PermissionRequestEvent) -> Option<Missing> {
    if event.target_missing {
        Some(Missing::YesNotOffered)
    } else if event.models.is_some() {
        Some(Missing::Choice)
    } else {
        None
    }
}

/// Enters the question `event` that the host holds open. A yes through the register holds until
/// the vault closes: that the window's "remember" counts too is spec 126 T066.
pub(super) fn enter(ctx: &CallContext, event: &PermissionRequestEvent) {
    let db = ctx.db.clone();
    // Weak: the host keeps the question, and with it this function.
    let host = Arc::downgrade(&ctx.host);
    let emitter = Arc::clone(&ctx.emitter);
    let device = ctx.device;
    let request_id = event.request_id.clone();
    let decide = move |yes: bool| {
        let Some(host) = host.upgrade() else {
            return false;
        };
        let Some(asked) = host.permissions.take(&request_id) else {
            return false;
        };
        emitter.emit(
            PERMISSION_REQUEST_CANCELLED,
            json!({ "requestId": request_id }),
        );
        let args = PermissionResolveArgs {
            request_id,
            decision: if yes {
                PermissionDecision::Allow
            } else {
                PermissionDecision::Deny
            },
            remember: false,
            model: None,
        };
        // Writing blocks, and whoever decides may be on the async runtime.
        std::thread::spawn(move || {
            let now = unix_millis(std::time::SystemTime::now());
            if let Err(error) = apply(&db, &host, emitter.as_ref(), device, asked, args, now) {
                log::warn!("extensions: a decided permission was not kept: {error}");
            }
        });
        true
    };
    let ticket = consent::register().enter(
        &event.request_id,
        facts(event),
        missing(event),
        Box::new(decide),
    );
    ctx.host.permissions.attach(&event.request_id, ticket);
}

#[cfg(test)]
#[path = "permission_consent_tests.rs"]
mod tests;
