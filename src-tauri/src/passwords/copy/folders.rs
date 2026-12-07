//! Copying a folder with everything below it: walks the subtree parents first, makes the folder copies and copies the entries inside.

use super::super::groups::is_in_trash;
use super::super::{groups, TRASH_GROUP_ID};
use super::{copy_item, CopyOptions, CopyReport};
use crate::error::Result;
use crate::storage::query::Query;
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;

/// A folder of the source subtree as the copy needs it.
pub(super) struct FolderRow {
    pub(super) id: String,
    pub(super) name: Option<String>,
    pub(super) description: Option<String>,
    pub(super) icon: Option<String>,
    pub(super) color: Option<String>,
    pub(super) parent_id: Option<String>,
}

/// The folder and every folder below it, parents before children. Read before anything is
/// written, so a folder copied into its own subtree does not copy its copy. The recursion runs on
/// the id alone, so `UNION` ends it even on a parent loop (see `groups.rs`); the order is made here.
pub(super) fn subtree(q: &mut impl Query, root: &str) -> Result<Vec<FolderRow>> {
    let rows = q.query_map(
        "WITH RECURSIVE below(id) AS ( \
           SELECT ?1 \
           UNION \
           SELECT g.id FROM haex_passwords_groups g JOIN below b ON g.parent_id = b.id) \
         SELECT g.id, g.name, g.description, g.icon, g.color, g.parent_id \
         FROM below b JOIN haex_passwords_groups g ON g.id = b.id ORDER BY g.rowid",
        params![root],
        |r| {
            Ok(FolderRow {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                icon: r.get(3)?,
                color: r.get(4)?,
                parent_id: r.get(5)?,
            })
        },
    )?;
    Ok(parents_first(rows, root))
}

/// `rows` from `root` down, each folder after its parent (breadth first, rowid order among
/// siblings); a folder reached twice through a loop comes once.
pub(super) fn parents_first(mut rows: Vec<FolderRow>, root: &str) -> Vec<FolderRow> {
    let mut ordered: Vec<FolderRow> = Vec::with_capacity(rows.len());
    if let Some(position) = rows.iter().position(|row| row.id == root) {
        ordered.push(rows.remove(position));
    }
    let mut next = 0;
    while next < ordered.len() {
        let parent = ordered[next].id.clone();
        let mut index = 0;
        while index < rows.len() {
            if rows[index].parent_id.as_deref() == Some(parent.as_str()) {
                ordered.push(rows.remove(index));
            } else {
                index += 1;
            }
        }
        next += 1;
    }
    ordered
}

pub(super) fn items_of(q: &mut impl Query, group_id: &str) -> Result<Vec<String>> {
    q.query_map(
        "SELECT item_id FROM haex_passwords_group_items WHERE group_id = ?1 ORDER BY rowid",
        params![group_id],
        |r| r.get::<_, String>(0),
    )
    .map_err(Into::into)
}

pub(super) fn copy_group(
    tx: &mut CrdtTransaction<'_>,
    root: &str,
    into: Option<&str>,
    suffix: &str,
    options: &CopyOptions,
    report: &mut CopyReport,
) -> Result<()> {
    let folders = subtree(tx, root)?;
    let mut items: Vec<(String, Vec<String>)> = Vec::with_capacity(folders.len());
    for folder in &folders {
        items.push((folder.id.clone(), items_of(tx, &folder.id)?));
    }
    let mut new_ids: Vec<(String, String)> = Vec::with_capacity(folders.len());
    for folder in &folders {
        let parent = if folder.id == root {
            into.map(str::to_string)
        } else {
            folder.parent_id.as_ref().and_then(|old| {
                new_ids
                    .iter()
                    .find(|(id, _)| id == old)
                    .map(|(_, new)| new.clone())
            })
        };
        // Names as they are: a folder without a name (import, another device) stays so, and only
        // the copied folder itself gets the suffix.
        let name = if folder.id == root {
            Some(format!(
                "{}{suffix}",
                folder.name.as_deref().unwrap_or_default()
            ))
        } else {
            folder.name.clone()
        };
        let created = groups::insert_group_row(
            tx,
            name.as_deref(),
            folder.description.as_deref(),
            folder.icon.as_deref(),
            folder.color.as_deref(),
            parent.as_deref(),
        )?;
        report.groups_created += 1;
        new_ids.push((folder.id.clone(), created));
    }
    for (old_folder, entries) in items {
        let new_folder = new_ids
            .iter()
            .find(|(id, _)| *id == old_folder)
            .map(|(_, new)| new.clone());
        for entry in entries {
            if let Some(links) = copy_item(tx, &entry, new_folder.as_deref(), None, options)? {
                report.items_created += 1;
                report.passkey_links += links;
            }
        }
    }
    Ok(())
}

pub(super) fn group_exists_outside_trash(q: &mut impl Query, id: &str) -> Result<bool> {
    let exists = q
        .query_row(
            "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = ?1",
            params![id],
            |r| r.get::<_, i64>(0),
        )?
        .unwrap_or(0)
        > 0;
    Ok(exists && id != TRASH_GROUP_ID && !is_in_trash(q, id)?)
}
