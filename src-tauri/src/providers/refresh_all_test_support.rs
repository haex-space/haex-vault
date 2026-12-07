//! What only the tests need of `refresh_all`: helpers that are no part of the app.

use super::*;

/// Reads the models of every chat provider but the local ones, one after the other; returns how
/// many providers answered.
pub(crate) async fn refresh_all(db: &VaultDb) -> usize {
    refresh_all_with(db, None, ChildRegistry::default()).await
}
