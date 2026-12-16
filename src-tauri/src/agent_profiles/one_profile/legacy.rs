//! The rights of a subject as the resolver read them until the update to one profile each (spec 083
//! data-model.md "Migration to one profile each", step 0): the vault preference of the active
//! profile, the member rows of an external agent, of a model and of its provider, read from every
//! row of the column `subject`.
//!
//! A copy that lives for the step and nothing else: it is what the "before" of the notice is
//! computed with, once the resolver itself no longer knows these rules. Do not call it from
//! anywhere else.

use haex_crdt::rusqlite::params;
use uuid::Uuid;

use super::ACTIVE_PROFILE_KEY;
use crate::agent_profiles::resolve::profile_rights;
use crate::agent_profiles::{member_id, scoped_member_id, store, Subject, STANDARD_PROFILE_ID};
use crate::mcp_server::grants::Rights;
use crate::storage::preferences::{self, PrefScope};
use crate::storage::query::Query;

/// What the member rows of one subject said.
#[derive(Default)]
struct Rows {
    profiles: Vec<Uuid>,
    unreadable: bool,
}

/// The profiles `subject` has a row in ("Standard" is a marker, never a profile of the list), and
/// whether a row cannot be read: an id that is neither of the two a row had, or a profile that is no
/// UUID.
fn rows(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<Rows> {
    let stored = q.query_map(
        "SELECT id, profile_id FROM haex_agent_profile_members WHERE subject = ?1",
        params![subject.key()],
        |row| Ok((row.get::<_, String>(0), row.get::<_, String>(1))),
    )?;
    let mut rows = Rows::default();
    for (id, profile) in stored {
        let profile = profile.ok().and_then(|text| Uuid::parse_str(&text).ok());
        match (id, profile) {
            (Ok(id), Some(profile))
                if id == scoped_member_id(subject, profile) || id == member_id(subject) =>
            {
                if profile != STANDARD_PROFILE_ID && !rows.profiles.contains(&profile) {
                    rows.profiles.push(profile);
                }
            }
            _ => rows.unreadable = true,
        }
    }
    Ok(rows)
}

/// Whether a row at an id this subject could have names another subject (a forged row).
fn forged(q: &mut impl Query, subject: &Subject, profile: Uuid) -> haex_crdt::Result<bool> {
    for id in [member_id(subject), scoped_member_id(subject, profile)] {
        if store::member_subject(q, &id)?.is_some_and(|stored| stored != subject.key()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The profile that applied to `subject`, `None` when it had no right.
fn applying(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<Option<Uuid>> {
    // An external agent was judged by its one profile alone, never by the active one.
    if matches!(subject, Subject::Agent(_)) {
        let own = rows(q, subject)?;
        if own.unreadable || own.profiles.len() > 1 {
            return Ok(None);
        }
        return Ok(Some(match own.profiles.first() {
            Some(profile) if store::profile(q, *profile)?.is_some() => *profile,
            _ => STANDARD_PROFILE_ID,
        }));
    }
    let active = match preferences::get(q, PrefScope::Vault, ACTIVE_PROFILE_KEY)? {
        None => STANDARD_PROFILE_ID,
        Some(text) => match Uuid::parse_str(&text) {
            Ok(id) => id,
            Err(_) => return Ok(None),
        },
    };
    let mut chain = vec![subject.clone()];
    if let Subject::Model(id) = subject {
        if let Some(model) = crate::storage::models::get_model(q, id)? {
            chain.push(Subject::Provider(model.provider_id));
        }
    }
    let mut profiles = Vec::new();
    for link in &chain {
        if forged(q, link, active)? {
            return Ok(None);
        }
        let own = rows(q, link)?;
        if own.unreadable {
            return Ok(None);
        }
        profiles.extend(own.profiles);
    }
    if active != STANDARD_PROFILE_ID
        && profiles.contains(&active)
        && store::profile(q, active)?.is_some()
    {
        return Ok(Some(active));
    }
    Ok(Some(STANDARD_PROFILE_ID))
}

/// The rights `subject` had by those rules.
pub(super) fn rights_of(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<Rights> {
    match applying(q, subject)? {
        Some(profile) => profile_rights(q, profile),
        None => Ok(Rights::default()),
    }
}
