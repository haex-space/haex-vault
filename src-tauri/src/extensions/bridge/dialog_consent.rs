//! An extension's confirmation dialog in the register of [`crate::consent`] (spec 126 T020).

use std::sync::Arc;

use super::dispatch::CallContext;
use crate::consent::{self, Asker, ConsentKind, Effect, Facts, Lasts, OpenTicket};
use crate::storage::query::Query as _;

/// Enters the dialog `request_id`. Its texts are the extension's own claim: `texts` are those the
/// window shows, the title, the message and the label of the yes.
pub(super) fn enter(ctx: &CallContext, request_id: &str, texts: &[Option<&str>]) -> OpenTicket {
    let extension = ctx.session.extension_id.to_string();
    let name = ctx.db.read_blocking(move |q| {
        q.query_row(
            "SELECT coalesce(display_name, name) FROM extensions WHERE id = ?1 \
             UNION ALL SELECT coalesce(display_name, name) FROM dev_extensions_no_sync \
             WHERE id = ?1",
            &[&extension],
            |r| r.get::<_, String>(0),
        )
    });
    let mut facts = Facts::new(
        ConsentKind::ExtensionConfirm,
        Asker::Claimed(name.ok().flatten().unwrap_or_default()),
        Lasts::Once,
        // What follows a yes is the extension's business and may not come back.
        Effect::ForGood,
    );
    let texts: Vec<&str> = texts.iter().flatten().copied().collect();
    facts.claim = Some(texts.join("\n"));
    let (host, id) = (Arc::downgrade(&ctx.host), request_id.to_owned());
    consent::register().enter(
        request_id,
        facts,
        None,
        Box::new(move |yes| {
            host.upgrade()
                .is_some_and(|host| host.resolve_dialog(&id, yes))
        }),
    )
}

#[cfg(test)]
#[path = "dialog_consent_tests.rs"]
mod tests;
