//! What only the tests need of `own_card`: helpers that are no part of the app.

use super::*;

/// The stored own card as `haex:card:` text, for tests that hand it to another vault.
pub(crate) fn stored_text(q: &mut impl Query) -> Result<Option<String>> {
    Ok(stored(q)?.map(|card| card.text()))
}
