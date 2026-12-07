//! What only the tests need of `add`: helpers that are no part of the app.

use super::*;

/// Adds a provider. API-key providers require a supported adapter,
/// `base_url`, and a non-empty `api_key`; `local` needs neither. For
/// `api_key` providers the model catalog is refreshed inline; if that call
/// fails the provider is kept and `refresh_error` is set so the frontend can
/// toast it.
pub(crate) async fn add(
    db: &VaultDb,
    args: AddProviderArgs,
    now: i64,
) -> Result<AddProviderResult> {
    add_with(db, args, now, None, ChildRegistry::default()).await
}
