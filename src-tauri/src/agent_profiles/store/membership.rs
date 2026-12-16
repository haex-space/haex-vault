//! The memberships of subjects in profiles (spec 083 FR-006, revised 2026-12-12): one row per external
//! agent and provider with an id derived from the subject, one row per membership for a model until
//! the resolver stops reading them. Split from `store` by its size; `store` re-exports it, so callers
//! keep writing `store::set_membership`.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use super::super::{member_id, scoped_member_id, Subject, STANDARD_PROFILE_ID};
use super::StoreError;
use crate::storage::query::Query;

/// The memberships of a subject as authorization reads them. A row this build cannot read fails
/// closed: it is reported, never skipped, so the resolver can give no right instead of a wider one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Memberships {
    /// The profiles the subject is a member of ("Standard" is not among them, see below).
    pub profiles: Vec<Uuid>,
    /// A model the user took out of "Standard" (spec 083 FR-006b): a row of the subject in
    /// "Standard" is the exception to "every subject is in Standard", so a model that is added
    /// later is in it without a row.
    pub left_standard: bool,
    /// A row of the subject that is not what its id says or names a profile that is no UUID.
    pub unreadable: bool,
}

/// The memberships of `subject`, validated against their deterministic row ids.
///
/// An external agent and a provider are in one profile (spec 083 FR-006, revised 2026-12-12): no row
/// or a row naming "Standard" is "Standard", one row is its profile, and two rows, which only an old
/// version leaves, read as "Standard" too. A model still has one row per membership.
pub fn memberships(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<Memberships> {
    let rows = q.query_map(
        "SELECT id, profile_id FROM haex_agent_profile_members WHERE subject = ?1",
        params![subject.key()],
        |row| Ok((row.get::<_, String>(0), row.get::<_, String>(1))),
    )?;
    if !matches!(subject, Subject::Model(_)) {
        return Ok(one_profile(subject, &rows));
    }
    let mut memberships = Memberships::default();
    for (id, profile) in rows {
        let profile = profile.ok().and_then(|text| Uuid::parse_str(&text).ok());
        match (id, profile) {
            (Ok(id), Some(profile))
                if id == scoped_member_id(subject, profile) || id == member_id(subject) =>
            {
                if profile == STANDARD_PROFILE_ID {
                    memberships.left_standard = true;
                } else if !memberships.profiles.contains(&profile) {
                    memberships.profiles.push(profile);
                }
            }
            _ => memberships.unreadable = true,
        }
    }
    Ok(memberships)
}

type MemberRow = (
    haex_crdt::rusqlite::Result<String>,
    haex_crdt::rusqlite::Result<String>,
);

/// What the rows of an external agent or a provider say (see [`memberships`]). A row this build
/// cannot read, or one whose id is not what its subject and profile derive, fails closed.
fn one_profile(subject: &Subject, rows: &[MemberRow]) -> Memberships {
    let [(id, profile)] = rows else {
        return Memberships::default();
    };
    let profile = profile
        .as_ref()
        .ok()
        .and_then(|text| Uuid::parse_str(text).ok());
    match (id, profile) {
        (Ok(id), Some(profile))
            if *id == member_id(subject) || *id == scoped_member_id(subject, profile) =>
        {
            Memberships {
                profiles: if profile == STANDARD_PROFILE_ID {
                    Vec::new()
                } else {
                    vec![profile]
                },
                ..Memberships::default()
            }
        }
        _ => Memberships {
            unreadable: true,
            ..Memberships::default()
        },
    }
}

/// Whether a row that could hold the membership of `subject` in `profile` names another subject: a
/// forged row at the id this build derives, so the subject fails closed (see `resolve`).
pub fn row_names_another_subject(
    q: &mut impl Query,
    subject: &Subject,
    profile: Uuid,
) -> haex_crdt::Result<bool> {
    for id in [member_id(subject), scoped_member_id(subject, profile)] {
        if member_subject(q, &id)?.is_some_and(|stored| stored != subject.key()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The subjects whose memberships apply to `subject`: itself, and for a model the provider it
/// belongs to (spec 083 PR M). A model whose row is not here (yet) has only its own.
pub fn chain(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<Vec<Subject>> {
    let mut chain = vec![subject.clone()];
    if let Subject::Model(id) = subject {
        if let Some(model) = crate::storage::models::get_model(q, id)? {
            chain.push(Subject::Provider(model.provider_id));
        }
    }
    Ok(chain)
}

/// The memberships that apply to `subject`: its own and those of its provider, added up. A model is
/// in a profile when it or its provider is, and out of "Standard" when either left it; one row this
/// build cannot read makes the whole answer unreadable.
pub fn effective_memberships(
    q: &mut impl Query,
    subject: &Subject,
) -> haex_crdt::Result<Memberships> {
    let mut all = Memberships::default();
    for link in chain(q, subject)? {
        let own = memberships(q, &link)?;
        all.unreadable |= own.unreadable;
        all.left_standard |= own.left_standard;
        for profile in own.profiles {
            if !all.profiles.contains(&profile) {
                all.profiles.push(profile);
            }
        }
    }
    Ok(all)
}

/// The subject named by a deterministic membership id, if a row with that id exists.
pub fn member_subject(q: &mut impl Query, id: &str) -> haex_crdt::Result<Option<String>> {
    q.query_row(
        "SELECT subject FROM haex_agent_profile_members WHERE id = ?1",
        params![id],
        |row| row.get::<_, String>(0),
    )
}

/// Puts a model into "Standard" or takes it out (spec 083 FR-006b). Every subject is in "Standard"
/// without a row, so taking a model out writes the row that says so and putting it back deletes it.
///
/// Only a model can leave "Standard" (revised 2026-12-12): an external agent or a provider is in one
/// profile, so for them this puts it into "Standard" and leaving is no choice.
pub fn set_in_standard(
    tx: &mut CrdtTransaction<'_>,
    subject: &Subject,
    in_standard: bool,
) -> haex_crdt::Result<()> {
    if !matches!(subject, Subject::Model(_)) {
        if in_standard {
            return set_membership(tx, subject, STANDARD_PROFILE_ID);
        }
        return Ok(());
    }
    if in_standard {
        return remove_member(tx, subject, STANDARD_PROFILE_ID);
    }
    insert_member(tx, subject, STANDARD_PROFILE_ID)
}

/// Puts `subject` into `profile`. An external agent or provider is in that profile alone afterwards
/// ([`set_membership`]); a model, whose rows the resolver still reads (until T116), becomes a member
/// of it besides its others. "Standard" has no row to add for a model, see [`set_in_standard`].
pub fn add_member(
    tx: &mut CrdtTransaction<'_>,
    subject: &Subject,
    profile: Uuid,
) -> haex_crdt::Result<()> {
    if !matches!(subject, Subject::Model(_)) {
        return set_membership(tx, subject, profile);
    }
    if profile == STANDARD_PROFILE_ID {
        return Ok(());
    }
    insert_member(tx, subject, profile)
}

/// Puts an external agent or a provider into `profile` and nowhere else (spec 083 FR-006, revised
/// 2026-12-12), in the one write the caller runs.
///
/// The membership is one row with the id of the subject ([`member_id`]), so this is an upsert of
/// that row, and two devices that choose different profiles at once write the same row: the sync
/// decides its `profile_id` column by the later write. "Standard" is written to the row too, never
/// a delete, so that every choice is one kind of write; a subject with nothing to replace gets no
/// row for it, since no row is "Standard". A row with another id (a PR H row, or a second row an old
/// version left) is deleted; one that holds the profile asked for already is kept as it is, as
/// deleting it and writing the same membership again would only churn.
pub fn set_membership(
    tx: &mut CrdtTransaction<'_>,
    subject: &Subject,
    profile: Uuid,
) -> haex_crdt::Result<()> {
    if profile != STANDARD_PROFILE_ID && super::profile(tx, profile)?.is_none() {
        return Err(StoreError::ProfileMissing.into());
    }
    if matches!(subject, Subject::Model(_)) {
        return add_member(tx, subject, profile);
    }
    let (id, wanted) = (member_id(subject), profile.to_string());
    let own = tx.query_row(
        "SELECT profile_id FROM haex_agent_profile_members WHERE id = ?1",
        params![id],
        |row| row.get::<_, String>(0),
    )?;
    let others = tx.query_map(
        "SELECT profile_id FROM haex_agent_profile_members WHERE subject = ?1 AND id <> ?2",
        params![subject.key(), id],
        |row| row.get::<_, String>(0),
    )?;
    match own {
        Some(current) if current == wanted => {}
        Some(_) => {
            tx.execute(
                "UPDATE haex_agent_profile_members SET profile_id = ?2 WHERE id = ?1",
                params![id, wanted],
            )?;
        }
        None if others.is_empty() && profile == STANDARD_PROFILE_ID => {}
        None if others == [wanted.clone()] => return Ok(()),
        None => {
            tx.execute(
                "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
                params![id, subject.key(), wanted],
            )?;
        }
    }
    if !others.is_empty() {
        tx.execute(
            "DELETE FROM haex_agent_profile_members WHERE subject = ?1 AND id <> ?2",
            params![subject.key(), id],
        )?;
    }
    Ok(())
}

/// Writes the membership unless the subject has it already, whatever the id of the row that holds
/// it (a legacy row counts, so adding never doubles a membership).
fn insert_member(
    tx: &mut CrdtTransaction<'_>,
    subject: &Subject,
    profile: Uuid,
) -> haex_crdt::Result<()> {
    let exists = tx
        .query_row(
            "SELECT COUNT(*) FROM haex_agent_profile_members WHERE subject = ?1 AND profile_id = ?2",
            params![subject.key(), profile.to_string()],
            |row| row.get::<_, i64>(0),
        )?
        .unwrap_or(0);
    if exists == 0 {
        tx.execute(
            "INSERT INTO haex_agent_profile_members (id, subject, profile_id) VALUES (?1, ?2, ?3)",
            params![
                scoped_member_id(subject, profile),
                subject.key(),
                profile.to_string()
            ],
        )?;
    }
    Ok(())
}

/// Removes the membership of `subject` in `profile`; the others stay. The row is matched by subject
/// and profile, whatever its id, so the removal is an ordinary delete of the row that holds the
/// membership. An external agent or provider that is in `profile` is put into "Standard" instead
/// ([`set_membership`]); one that is in another profile is left alone.
pub fn remove_member(
    tx: &mut CrdtTransaction<'_>,
    subject: &Subject,
    profile: Uuid,
) -> haex_crdt::Result<()> {
    if !matches!(subject, Subject::Model(_)) {
        let holds = tx
            .query_row(
                "SELECT COUNT(*) FROM haex_agent_profile_members WHERE subject = ?1 AND profile_id = ?2",
                params![subject.key(), profile.to_string()],
                |row| row.get::<_, i64>(0),
            )?
            .unwrap_or(0);
        if holds > 0 {
            return set_membership(tx, subject, STANDARD_PROFILE_ID);
        }
        return Ok(());
    }
    tx.execute(
        "DELETE FROM haex_agent_profile_members WHERE subject = ?1 AND profile_id = ?2",
        params![subject.key(), profile.to_string()],
    )?;
    Ok(())
}

/// Removes every membership of `subject` (the agent is revoked).
pub fn remove_all_memberships(
    tx: &mut CrdtTransaction<'_>,
    subject: &Subject,
) -> haex_crdt::Result<()> {
    tx.execute(
        "DELETE FROM haex_agent_profile_members WHERE subject = ?1",
        params![subject.key()],
    )?;
    Ok(())
}

/// The subjects that are members of `profile`, as stored.
pub fn members(q: &mut impl Query, profile: Uuid) -> haex_crdt::Result<Vec<String>> {
    q.query_map(
        "SELECT subject FROM haex_agent_profile_members WHERE profile_id = ?1 ORDER BY subject",
        params![profile.to_string()],
        |row| row.get::<_, String>(0),
    )
}
