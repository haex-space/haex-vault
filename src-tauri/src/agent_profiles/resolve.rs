//! The rights of a subject (spec 083, data-model.md "Resolution"): the profile of its member row (a
//! model: that of its provider), else "Standard", read through the converter `mcp_server::grant_rows`
//! uses for every rights row.

use uuid::Uuid;

use super::{store, Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::grant_rows::{names_memory, rights_of as rights_from_rows};
use crate::mcp_server::grants::{default_rights, MemoryLevel, Rights};
use crate::storage::providers::{self, ProviderCapability, ProviderKind};
use crate::storage::query::Query;

/// A row-less legacy Codex model is still identified by its provider-qualified id. It has no model
/// catalog row, but authorization must follow the same provider membership as a persisted model.
fn provider_of_model(q: &mut impl Query, id: &str) -> haex_crdt::Result<Option<Uuid>> {
    if let Some(model) = crate::storage::models::get_model(q, id)? {
        return Ok(Some(model.provider_id));
    }
    let Some((provider_id, model_id)) = id.split_once(':') else {
        return Ok(None);
    };
    if model_id != crate::adapters::cli_delegate::LEGACY_MODEL_ID {
        return Ok(None);
    }
    let Ok(provider_id) = Uuid::parse_str(provider_id) else {
        return Ok(None);
    };
    let Some(provider) = providers::get_provider(q, provider_id)? else {
        return Ok(None);
    };
    Ok((provider.kind == ProviderKind::CliDelegate
        && provider.capability == ProviderCapability::Chat
        && provider.adapter.as_deref() == Some("codex"))
    .then_some(provider_id))
}

/// The profile that applies to `subject` now, or `None` when what is stored cannot be read.
///
/// - An external agent and a provider are judged by their one row (spec 083 FR-006, revised
///   2026-12-12): no row is "Standard", one row that profile, several rows (an old version left
///   them) "Standard", and a row this build cannot read, or one at the id of another subject:
///   `None`, no right (FR-012), never a wider one.
/// - A model has no row of its own; it is in the profile of its provider (FR-034). A model whose
///   record is gone is in "Standard".
/// - A profile whose row is gone (deleted on another device, not synced yet) is "Standard".
fn applying(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<Option<Uuid>> {
    let owner = match subject {
        Subject::Model(id) => match provider_of_model(q, id)? {
            Some(provider) => Subject::Provider(provider),
            None => return Ok(Some(STANDARD_PROFILE_ID)),
        },
        other => other.clone(),
    };
    if store::row_names_another_subject(q, &owner)? {
        return Ok(None);
    }
    let memberships = store::memberships(q, &owner)?;
    if memberships.unreadable {
        return Ok(None);
    }
    Ok(Some(match memberships.profiles.first() {
        Some(profile) if store::profile(q, *profile)?.is_some() => *profile,
        _ => STANDARD_PROFILE_ID,
    }))
}

/// The profile a remembered browser permission may update. Unlike the display lookup, this
/// refuses an unreadable membership instead of silently choosing Standard.
pub fn profile_for_remember(
    q: &mut impl Query,
    subject: &Subject,
) -> haex_crdt::Result<Option<Uuid>> {
    applying(q, subject)
}

/// The rights of `subject`: those of [`applying`], none when that cannot be read, and for
/// "Standard" without a row of its own the factory rights ([`default_rights`]). A rights row this
/// build cannot read is skipped by the converter, so it gives less, not more.
pub fn rights_of(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<Rights> {
    match applying(q, subject)? {
        Some(profile) => profile_rights(q, profile),
        None => Ok(Rights::default()),
    }
}

/// How the Abo-Agent's own tools run for the model `model` (spec 083 FR-030): the group `delegate`
/// of the profile that applies to it; a profile without the group, or one this build cannot read,
/// asks for every call.
pub fn delegate_rights(
    q: &mut impl Query,
    model: &str,
) -> haex_crdt::Result<crate::mcp_server::grants::DelegateRights> {
    Ok(rights_of(q, &Subject::Model(model.to_owned()))?
        .delegate
        .unwrap_or_else(crate::mcp_server::grants::DelegateRights::asking))
}

/// The profile that applies to `subject`, with its name: what a page shows next to an agent and
/// where a remembered answer is written. Follows [`rights_of`] except that something this build
/// cannot read shows "Standard" (the rights are none).
pub fn profile_of(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<(Uuid, String)> {
    if let Some(id) = applying(q, subject)? {
        if let Some(profile) = store::profile(q, id)? {
            return Ok((profile.id, profile.name));
        }
    }
    Ok((STANDARD_PROFILE_ID, store::STANDARD_NAME.to_owned()))
}

/// The rights of a profile; one that has no row counts as "Standard".
pub fn profile_rights(q: &mut impl Query, profile: Uuid) -> haex_crdt::Result<Rights> {
    if store::profile(q, profile)?.is_none() {
        if profile != STANDARD_PROFILE_ID {
            return standard_rights(q);
        }
        return Ok(default_rights());
    }
    let rows = store::rights_rows(q, profile)?;
    // "Standard" edited before spec 097 has no row of the memory and keeps its factory level
    // (FR-006); any other profile without the row has it off.
    let keeps_factory_memory = profile == STANDARD_PROFILE_ID && !names_memory(&rows);
    let mut rights = rights_from_rows(rows);
    if keeps_factory_memory {
        rights.memory = MemoryLevel::ReadWrite;
    }
    Ok(rights)
}

/// What "Standard" gives right now on this device: the factory rights until it is edited.
pub fn standard_rights(q: &mut impl Query) -> haex_crdt::Result<Rights> {
    profile_rights(q, STANDARD_PROFILE_ID)
}

/// `rights` as rows would store them, so two values of the same rights compare equal: the way to
/// ask whether an agent has what "Standard" gives.
pub fn normalized(rights: &Rights) -> Rights {
    rights_from_rows(crate::mcp_server::grant_rows::rows_of(rights))
}
