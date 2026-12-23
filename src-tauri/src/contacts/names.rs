//! Read-time contact name defaults for vault identities.

use super::ids;
use super::model::Head;
use super::share::name::name_for;
use crate::error::Result;
use crate::storage::query::Query;

/// Adds the generated given and family names when the contact has a vault identity and no name.
/// Existing user-provided name parts are kept as-is.
pub(crate) fn with_generated_vault_name(
    q: &mut impl Query,
    contact_id: &str,
    mut head: Head,
) -> Result<Head> {
    // `name_for` cannot generate defaults when any user-provided name part is present. Avoid
    // looking up and verifying the card again for the common named-contact path.
    let has_name_parts = [
        &head.name_prefix,
        &head.given_name,
        &head.middle_name,
        &head.family_name,
        &head.name_suffix,
    ]
    .into_iter()
    .any(|part| {
        part.as_deref()
            .is_some_and(|value| !value.trim().is_empty())
    });
    if has_name_parts {
        return Ok(head);
    }

    let vault = if ids::is_self(contact_id) {
        crate::sync::keys::vault_pubkey(q)?
    } else {
        super::card::received::stored_of_contact(q, contact_id)?.map(|card| card.card.vault)
    };
    if let Some(vault) = vault {
        let (_, parts) = name_for(&head, Some(vault));
        head.given_name = parts.given;
        head.family_name = parts.family;
    }
    Ok(head)
}
