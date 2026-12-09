//! What only the tests need of `providers`: helpers that are no part of the app.

use super::*;

/// Shared refresh core used by both [`add_provider`] and
/// [`refresh_provider_models`]. Returns the number of models cached.
pub(super) async fn do_refresh(db: &VaultDb, provider: &Provider) -> Result<usize> {
    let stored = provider.clone();
    db.write(move |tx| {
        if storage::get_provider(tx, stored.id)?.is_none() {
            storage::insert_provider(tx, &stored)?;
        }
        Ok(())
    })
    .await?;
    do_refresh_with(db, provider, None, ChildRegistry::default()).await
}
