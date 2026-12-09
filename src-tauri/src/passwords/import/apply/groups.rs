//! Writes the folders of an import: reuses a folder the vault had before with the same name, creates the others and stores the source's icon.

use super::super::IconRef;
use crate::error::Result;
use crate::passwords::{binaries, clock, trash, TRASH_GROUP_ID};
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use std::collections::HashMap;
use uuid::Uuid;
pub(super) struct GroupResult {
    pub(super) ids: HashMap<String, String>,
    pub(super) created: Vec<String>,
    pub(super) new_binaries: Vec<String>,
    pub(super) trash_created: bool,
}

pub(super) fn exists(tx: &mut CrdtTransaction<'_>, sql: &str, id: &str) -> Result<bool> {
    Ok(tx
        .query_row(sql, params![id], |r| r.get::<_, i64>(0))?
        .unwrap_or(0)
        > 0)
}

/// A picture of the source as the text of the `icon` column: the name of a picture of haex-vault, or
/// `binary:<hash>` for a picture of its own (its bytes become a binary of type `icon`).
pub(super) fn icon_text(
    tx: &mut CrdtTransaction<'_>,
    icon: Option<&IconRef>,
    new_binaries: &mut Vec<String>,
) -> Result<Option<String>> {
    Ok(match icon {
        None => None,
        Some(IconRef::Standard(name)) => Some(name.clone()),
        Some(IconRef::Custom(bytes)) => {
            let hash = binaries::hash_bytes(bytes);
            if binaries::ensure_binary(tx, &hash, bytes, "icon")? {
                new_binaries.push(hash.clone());
            }
            Some(format!("binary:{hash}"))
        }
    })
}

pub(super) fn write_groups(
    tx: &mut CrdtTransaction<'_>,
    groups: &[super::super::ImportGroup],
    needs_trash: bool,
) -> Result<GroupResult> {
    let mut result = GroupResult {
        ids: HashMap::new(),
        created: Vec::new(),
        new_binaries: Vec::new(),
        trash_created: false,
    };
    if needs_trash {
        result.trash_created = !exists(
            tx,
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = ?1",
            TRASH_GROUP_ID,
        )?;
        trash::ensure_trash(tx)?;
    }
    let now = clock::now();
    for group in groups {
        if group.is_recycle_bin {
            result
                .ids
                .insert(group.reference.clone(), TRASH_GROUP_ID.to_string());
            continue;
        }
        let parent = group
            .parent_ref
            .as_ref()
            .and_then(|r| result.ids.get(r))
            .cloned();
        // A repeated import must not duplicate the tree (spec 037 FR-017): a folder the vault
        // already had with this name at this place is used, and stays out of the ledger.
        if let Some(id) = existing_group(tx, &group.name, parent.as_deref(), &result.created)? {
            result.ids.insert(group.reference.clone(), id);
            continue;
        }
        let id = Uuid::new_v4().to_string();
        let previous = group
            .previous_parent_ref
            .as_ref()
            .and_then(|r| result.ids.get(r))
            .cloned();
        let icon = icon_text(tx, group.icon.as_ref(), &mut result.new_binaries)?;
        tx.execute(
            "INSERT INTO haex_passwords_groups \
             (id, name, description, icon, color, sort_order, parent_id, trashed_from_parent_id, \
              created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                id,
                group.name,
                group.description,
                icon,
                group.color,
                group.sort_order,
                parent,
                previous,
                now
            ],
        )?;
        result.ids.insert(group.reference.clone(), id.clone());
        result.created.push(id);
    }
    Ok(result)
}

/// A folder the vault had before this run with exactly this name under this parent (`None`: at
/// the top). Folders the run created itself are not matched, so two equal siblings of one source
/// stay two.
pub(super) fn existing_group(
    tx: &mut CrdtTransaction<'_>,
    name: &str,
    parent: Option<&str>,
    created: &[String],
) -> Result<Option<String>> {
    let ids: Vec<String> = tx.query_map(
        "SELECT id FROM haex_passwords_groups \
         WHERE name = ?1 AND COALESCE(parent_id, '') = COALESCE(?2, '') AND id <> ?3 \
         ORDER BY created_at, id",
        params![name, parent, TRASH_GROUP_ID],
        |r| r.get(0),
    )?;
    Ok(ids.into_iter().find(|id| !created.contains(id)))
}
