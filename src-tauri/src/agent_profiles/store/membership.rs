//! The memberships of subjects in profiles (spec 083 FR-006, revised 2026-12-12): one row per external
//! agent and per provider, with an id derived from the subject. A model has no row; it follows its
//! provider (FR-034). Split from `store` by its size; `store` re-exports it, so callers keep writing
//! `store::set_membership`.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use super::super::{member_id, scoped_member_id, Subject, STANDARD_PROFILE_ID};
use super::StoreError;
use crate::storage::query::Query;

/// The membership of a subject as authorization reads it. A row this build cannot read fails
/// closed: it is reported, never skipped, so the resolver can give no right instead of a wider one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Memberships {
    /// The profile the subject is a member of: none, or one ("Standard" is not among them, see below).
    pub profiles: Vec<Uuid>,
    /// A row of the subject that is not what its id says or names a profile that is no UUID.
    pub unreadable: bool,
}

/// The membership of `subject`, validated against its deterministic row id.
///
/// An external agent and a provider are in one profile (spec 083 FR-006, revised 2026-12-12): no row
/// or a row naming "Standard" is "Standard", one row is its profile, and two rows, which only an old
/// version leaves, read as "Standard" too. A model has no membership of its own and reads as none.
pub fn memberships(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<Memberships> {
    if matches!(subject, Subject::Model(_)) {
        return Ok(Memberships::default());
    }
    let rows = q.query_map(
        "SELECT id, profile_id FROM haex_agent_profile_members WHERE subject = ?1",
        params![subject.key()],
        |row| Ok((row.get::<_, String>(0), row.get::<_, String>(1))),
    )?;
    Ok(one_profile(subject, &rows))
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

/// Whether the row at the id this build derives for `subject` names another subject: a forged row,
/// which the next write of `subject` would rewrite, so it fails closed (see `resolve`).
pub fn row_names_another_subject(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<bool> {
    Ok(member_subject(q, &member_id(subject))?.is_some_and(|stored| stored != subject.key()))
}

/// The subject named by a deterministic membership id, if a row with that id exists.
pub fn member_subject(q: &mut impl Query, id: &str) -> haex_crdt::Result<Option<String>> {
    q.query_row(
        "SELECT subject FROM haex_agent_profile_members WHERE id = ?1",
        params![id],
        |row| row.get::<_, String>(0),
    )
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
        return Err(StoreError::ModelHasNone.into());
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

/// Removes the membership of `subject` in `profile`: an external agent or a provider that is in
/// `profile` is put into "Standard" ([`set_membership`]); one that is in another profile is left
/// alone. A model has none to remove.
pub fn remove_member(
    tx: &mut CrdtTransaction<'_>,
    subject: &Subject,
    profile: Uuid,
) -> haex_crdt::Result<()> {
    if matches!(subject, Subject::Model(_)) {
        return Err(StoreError::ModelHasNone.into());
    }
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
