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
    if rows.is_empty() {
        return Memberships::default();
    }
    let mut profiles = Vec::with_capacity(rows.len());
    for (id, profile) in rows {
        let profile = profile
            .as_ref()
            .ok()
            .and_then(|text| Uuid::parse_str(text).ok());
        match (id, profile) {
            (Ok(id), Some(profile))
                if *id == member_id(subject) || *id == scoped_member_id(subject, profile) =>
            {
                profiles.push(profile);
            }
            _ => {
                return Memberships {
                    unreadable: true,
                    ..Memberships::default()
                };
            }
        }
    }
    if profiles.len() != 1 {
        return Memberships::default();
    }
    Memberships {
        profiles: if profiles[0] == STANDARD_PROFILE_ID {
            Vec::new()
        } else {
            profiles
        },
        ..Memberships::default()
    }
}

/// Whether any stored row names `subject`, including legacy or unreadable rows.
pub fn has_membership_rows(q: &mut impl Query, subject: &Subject) -> haex_crdt::Result<bool> {
    Ok(q.query_row(
        "SELECT EXISTS(SELECT 1 FROM haex_agent_profile_members WHERE subject = ?1)",
        params![subject.key()],
        |row| row.get::<_, bool>(0),
    )?
    .unwrap_or(false))
}

/// Whether the row at the id this build derives for `subject` names another subject: a forged row,
/// which the next explicit assignment repairs (see `set_membership`).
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
/// decides its `profile_id` column by the later write. Every explicit choice updates `profile_id`,
/// even if its value is unchanged, so a newer choice wins over an older remote write. "Standard" is
/// written to the row too, never a delete; a subject with nothing to replace gets no row for it.
/// Rows with another id are removed when a canonical row is written.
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
        "SELECT subject, profile_id FROM haex_agent_profile_members WHERE id = ?1",
        params![id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let others = tx.query_map(
        "SELECT id, profile_id FROM haex_agent_profile_members WHERE subject = ?1 AND id <> ?2",
        params![subject.key(), id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    match own {
        Some((_, existing_profile)) if existing_profile == wanted => {
            // SQLite's CRDT trigger advances a column HLC only when its value changes. To record
            // the user's repeated choice as a fresh write, make a reversible intermediate value
            // inside this transaction; only the final value is visible after commit.
            let intermediate = if profile == STANDARD_PROFILE_ID {
                Uuid::nil().to_string()
            } else {
                STANDARD_PROFILE_ID.to_string()
            };
            tx.execute(
                "UPDATE haex_agent_profile_members SET profile_id = ?2 WHERE id = ?1",
                params![id, intermediate],
            )?;
            tx.execute(
                "UPDATE haex_agent_profile_members SET subject = ?2, profile_id = ?3 WHERE id = ?1",
                params![id, subject.key(), wanted],
            )?;
        }
        Some(_) => {
            // Rewrite subject too: a row at this deterministic id may have been corrupted to name
            // someone else. The explicit assignment repairs it and refreshes the CRDT clock even
            // when the selected profile has not changed.
            tx.execute(
                "UPDATE haex_agent_profile_members SET subject = ?2, profile_id = ?3 WHERE id = ?1",
                params![id, subject.key(), wanted],
            )?;
        }
        None if others.is_empty() && profile == STANDARD_PROFILE_ID => return Ok(()),
        None if others.len() == 1 && others[0].1 == wanted => {
            // Preserve a valid legacy row id but record that the user chose it again now.
            let legacy_id = others[0].0.clone();
            let intermediate = if profile == STANDARD_PROFILE_ID {
                Uuid::nil().to_string()
            } else {
                STANDARD_PROFILE_ID.to_string()
            };
            tx.execute(
                "UPDATE haex_agent_profile_members SET profile_id = ?2 WHERE id = ?1",
                params![legacy_id, intermediate],
            )?;
            tx.execute(
                "UPDATE haex_agent_profile_members SET profile_id = ?2 WHERE id = ?1",
                params![legacy_id, wanted],
            )?;
            return Ok(());
        }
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
