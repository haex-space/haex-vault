//! The three tables of spec 083 (data-model.md): profiles, their rights rows and the memberships of
//! subjects. Reads take `&mut impl Query` (a transaction or the read-only view), writes take the
//! CRDT transaction, so a caller can read and write in one `write`. Deletes are explicit, so each
//! row leaves its own delete marker (the tables have no cascading foreign key).

use std::collections::HashMap;

use haex_crdt::rusqlite::params;
use haex_crdt::rusqlite::types::Value;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use super::{grant_id, STANDARD_PROFILE_ID};
use crate::mcp_server::grant_rows::{rows_of, GrantRow};
use crate::mcp_server::grants::Rights;
use crate::storage::query::Query;

mod membership;
pub use membership::*;

/// The name stored for "Standard" when its row is first written. The pages show a translated
/// label for the profile with [`STANDARD_PROFILE_ID`] and ignore this one.
pub const STANDARD_NAME: &str = "Standard";

/// Why a write was refused.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// A profile needs a name.
    #[error("the name is empty")]
    NameEmpty,
    /// "Standard" cannot be renamed or deleted (FR-001).
    #[error("the profile Standard cannot be renamed or deleted")]
    StandardFixed,
    /// The selected profile was deleted before the assignment transaction.
    #[error("the selected profile no longer exists")]
    ProfileMissing,
    /// A model is in the profile of its provider and has none of its own (FR-034).
    #[error("a model follows its provider and has no membership of its own")]
    ModelHasNone,
    #[error(transparent)]
    Db(#[from] haex_crdt::Error),
}

impl From<StoreError> for haex_crdt::Error {
    /// For callers inside a CRDT write that only return `haex_crdt::Result`.
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Db(error) => error,
            other => haex_crdt::Error::consumer(other.to_string()),
        }
    }
}

/// A profile row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: Uuid,
    pub name: String,
}

fn profile_of(row: &haex_crdt::rusqlite::Row<'_>) -> haex_crdt::rusqlite::Result<Option<Profile>> {
    let id: String = row.get(0)?;
    let name: String = row.get(1)?;
    Ok(Uuid::parse_str(&id).ok().map(|id| Profile { id, name }))
}

/// Every profile that has a row. "Standard" is in it only once it has been edited.
pub fn profiles(q: &mut impl Query) -> haex_crdt::Result<Vec<Profile>> {
    Ok(q.query_map(
        "SELECT id, name FROM haex_agent_profiles ORDER BY name COLLATE NOCASE, id",
        params![],
        profile_of,
    )?
    .into_iter()
    .flatten()
    .collect())
}

/// The profile with `id`, if it has a row.
pub fn profile(q: &mut impl Query, id: Uuid) -> haex_crdt::Result<Option<Profile>> {
    Ok(q.query_row(
        "SELECT id, name FROM haex_agent_profiles WHERE id = ?1",
        params![id.to_string()],
        profile_of,
    )?
    .flatten())
}

fn checked_name(name: &str) -> Result<&str, StoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(StoreError::NameEmpty);
    }
    Ok(name)
}

/// Creates a profile. Another profile may have the same name (FR-002); only the id identifies.
pub fn create_profile(
    tx: &mut CrdtTransaction<'_>,
    id: Uuid,
    name: &str,
) -> Result<(), StoreError> {
    let name = checked_name(name)?;
    tx.execute(
        "INSERT INTO haex_agent_profiles (id, name) VALUES (?1, ?2)",
        params![id.to_string(), name],
    )?;
    Ok(())
}

/// Renames a profile. "Standard" keeps its name.
pub fn rename_profile(
    tx: &mut CrdtTransaction<'_>,
    id: Uuid,
    name: &str,
) -> Result<(), StoreError> {
    if id == STANDARD_PROFILE_ID {
        return Err(StoreError::StandardFixed);
    }
    let name = checked_name(name)?;
    tx.execute(
        "UPDATE haex_agent_profiles SET name = ?2 WHERE id = ?1",
        params![id.to_string(), name],
    )?;
    Ok(())
}

/// Writes the row of "Standard" when it has none: its first edit materialises it.
fn ensure_standard(tx: &mut CrdtTransaction<'_>) -> haex_crdt::Result<()> {
    if profile(tx, STANDARD_PROFILE_ID)?.is_none() {
        tx.execute(
            "INSERT INTO haex_agent_profiles (id, name) VALUES (?1, ?2)",
            params![STANDARD_PROFILE_ID.to_string(), STANDARD_NAME],
        )?;
    }
    Ok(())
}

/// The rights rows of a profile, unread.
pub fn rights_rows(q: &mut impl Query, profile: Uuid) -> haex_crdt::Result<Vec<GrantRow>> {
    q.query_map(
        "SELECT grant_group, grant_key, level, scope_tags FROM haex_agent_profile_grants \
         WHERE profile_id = ?1 AND typeof(grant_group) = 'text' \
           AND typeof(grant_key) = 'text' AND typeof(level) = 'text' \
           AND (scope_tags IS NULL OR typeof(scope_tags) = 'text')",
        params![profile.to_string()],
        |row| {
            Ok(GrantRow {
                group: row.get(0)?,
                key: row.get(1)?,
                level: row.get(2)?,
                tags: row.get(3)?,
            })
        },
    )
}

/// Replaces the rights of a profile. The caller has validated them (`grants::validate`). The first
/// edit of "Standard" writes its profile row too.
///
/// Only the rows that differ are written: a row written again is newer than a delete another
/// device made meanwhile, and would bring a revoked right back.
pub fn set_rights(
    tx: &mut CrdtTransaction<'_>,
    profile: Uuid,
    rights: &Rights,
) -> haex_crdt::Result<()> {
    if profile == STANDARD_PROFILE_ID {
        ensure_standard(tx)?;
    }
    let mut stored: HashMap<String, (Value, Value)> = tx
        .query_map(
            "SELECT id, level, scope_tags FROM haex_agent_profile_grants WHERE profile_id = ?1",
            params![profile.to_string()],
            |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))),
        )?
        .into_iter()
        .collect();
    for row in rows_of(rights) {
        let id = grant_id(profile, &row.group, &row.key);
        let level = Value::Text(row.level.clone());
        let tags = row.tags.clone().map_or(Value::Null, Value::Text);
        match stored.remove(&id) {
            Some(old) if old.0 == level && old.1 == tags => {}
            Some(_) => {
                tx.execute(
                    "UPDATE haex_agent_profile_grants SET level = ?2, scope_tags = ?3 \
                     WHERE id = ?1",
                    params![id, row.level, row.tags],
                )?;
            }
            None => {
                tx.execute(
                    "INSERT INTO haex_agent_profile_grants (id, profile_id, grant_group, \
                     grant_key, level, scope_tags) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        id,
                        profile.to_string(),
                        row.group,
                        row.key,
                        row.level,
                        row.tags,
                    ],
                )?;
            }
        }
    }
    for id in stored.into_keys() {
        tx.execute(
            "DELETE FROM haex_agent_profile_grants WHERE id = ?1",
            params![id],
        )?;
    }
    Ok(())
}

/// Removes the file rights of every profile that name the storage `storage_id` and its encrypted
/// folders; part of removing the storage (spec 044 R14, spec 083 FR-033). An ordinary delete, so
/// every device converges.
pub fn remove_storage_rights(
    tx: &mut CrdtTransaction<'_>,
    storage_id: &str,
) -> haex_crdt::Result<()> {
    tx.execute(
        "DELETE FROM haex_agent_profile_grants WHERE grant_group = 'files' \
         AND (grant_key = 'storage:' || ?1 OR substr(grant_key, 1, length(?1) + 8) = 'folder:' || ?1 || '/')",
        params![storage_id],
    )?;
    Ok(())
}

/// Deletes a profile with its rights rows and its member rows, in one write, each an explicit
/// delete; its members are in "Standard" afterwards. Returns how many subjects were members of it
/// (FR-009).
pub fn delete_profile(tx: &mut CrdtTransaction<'_>, id: Uuid) -> Result<usize, StoreError> {
    if id == STANDARD_PROFILE_ID {
        return Err(StoreError::StandardFixed);
    }
    let moved = members(tx, id)?.len();
    tx.execute(
        "DELETE FROM haex_agent_profile_grants WHERE profile_id = ?1",
        params![id.to_string()],
    )?;
    tx.execute(
        "DELETE FROM haex_agent_profile_members WHERE profile_id = ?1",
        params![id.to_string()],
    )?;
    tx.execute(
        "DELETE FROM haex_agent_profiles WHERE id = ?1",
        params![id.to_string()],
    )?;
    Ok(moved)
}
