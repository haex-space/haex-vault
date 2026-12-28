//! Tags of the entries (spec 034, FR-011, research R2): creating a tag by name, the tags of an
//! entry, renaming, deleting and the bulk operations.
//!
//! There is no UNIQUE constraint (a conflict halts the sync): a tag's id is derived from its name
//! (`ids::tag_id`), and the application keeps names unique by [`fold`] — case, surrounding space and
//! the spelling of umlauts do not make a second tag.

use std::collections::BTreeSet;

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;

use super::ids::{fold, item_tag_id, tag_id};
use crate::error::{HaexError, Result};
use crate::storage::query::Query;

/// The longest tag name, in characters.
pub const MAX_TAG_NAME_CHARS: usize = 64;

/// The trimmed name, or `InvalidInput` with the reason `empty` or `too_long`.
pub fn validate_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(HaexError::InvalidInput {
            reason: "empty".to_string(),
        });
    }
    if trimmed.chars().count() > MAX_TAG_NAME_CHARS {
        return Err(HaexError::InvalidInput {
            reason: "too_long".to_string(),
        });
    }
    Ok(trimmed.to_string())
}

/// The id of the tag with this name (by [`fold`]), created when there is none. The stored spelling
/// of an existing tag stays, the spelling of the first creator wins. A renamed tag keeps its old id,
/// so the lookup goes by the folded name, not by the derived id, and a new tag under the old name
/// takes a random id because the derived one is still in use.
pub fn get_or_create(tx: &mut CrdtTransaction<'_>, name: &str) -> Result<String> {
    let name = validate_name(name)?;
    let wanted = fold(&name);
    let existing: Vec<(String, String)> =
        tx.query_map("SELECT id, name FROM haex_passwords_tags", &[], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    if let Some((id, _)) = existing.iter().find(|(_, stored)| fold(stored) == wanted) {
        return Ok(id.clone());
    }
    let mut id = tag_id(&name).to_string();
    if existing.iter().any(|(taken, _)| *taken == id) {
        id = uuid::Uuid::new_v4().to_string();
    }
    tx.execute(
        "INSERT INTO haex_passwords_tags (id, name, created_at) VALUES (?1, ?2, ?3)",
        params![id, name, super::clock::now()],
    )?;
    Ok(id)
}

/// Makes the tags of the entry exactly `names` (by [`fold`]): links that are no longer wanted go,
/// missing links come, existing links stay untouched so a concurrent change of another link merges.
pub fn set_item_tags(tx: &mut CrdtTransaction<'_>, item_id: &str, names: &[String]) -> Result<()> {
    let mut wanted = BTreeSet::new();
    for name in names {
        wanted.insert(get_or_create(tx, name)?);
    }
    let current: Vec<(String, String)> = tx.query_map(
        "SELECT id, tag_id FROM haex_passwords_item_tags WHERE item_id = ?1",
        params![item_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    for (link_id, tag) in &current {
        if !wanted.contains(tag) {
            tx.execute(
                "DELETE FROM haex_passwords_item_tags WHERE id = ?1",
                params![link_id],
            )?;
        }
    }
    let have: BTreeSet<&String> = current.iter().map(|(_, tag)| tag).collect();
    for tag in wanted.iter().filter(|tag| !have.contains(tag)) {
        tx.execute(
            "INSERT INTO haex_passwords_item_tags (id, item_id, tag_id) VALUES (?1, ?2, ?3)",
            params![item_tag_id(item_id, tag).to_string(), item_id, tag],
        )?;
    }
    Ok(())
}

/// The tag names of an entry, in their stored spelling.
pub fn names_of_item(q: &mut impl Query, item_id: &str) -> Result<Vec<String>> {
    Ok(q.query_map(
        "SELECT t.name FROM haex_passwords_item_tags it \
         JOIN haex_passwords_tags t ON t.id = it.tag_id \
         WHERE it.item_id = ?1 ORDER BY t.name",
        params![item_id],
        |r| r.get::<_, String>(0),
    )?)
}

/// The stored name of a tag, `None` when there is no such tag.
pub fn name_of(q: &mut impl Query, id: &str) -> Result<Option<String>> {
    Ok(q.query_row(
        "SELECT name FROM haex_passwords_tags WHERE id = ?1",
        params![id],
        |r| r.get::<_, String>(0),
    )?)
}

/// Whether a tag other than those in `except` has this name (already folded) in `all`, the rule
/// of the unique name for a rename and for a merge that names its result.
fn name_taken(all: &[(String, String)], wanted: &str, except: &[&str]) -> bool {
    all.iter()
        .any(|(tag, stored)| !except.contains(&tag.as_str()) && fold(stored) == wanted)
}

/// Checks that callers supplied every persisted id represented by one displayed folded-name tag.
fn checked_display_group(tx: &mut CrdtTransaction<'_>, ids: &[String]) -> Result<BTreeSet<String>> {
    let requested: BTreeSet<String> = ids.iter().cloned().collect();
    let all: Vec<(String, String)> =
        tx.query_map("SELECT id, name FROM haex_passwords_tags", &[], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let Some((_, first_name)) = all.iter().find(|(id, _)| requested.contains(id)) else {
        return Err(HaexError::PasswordsNotFound);
    };
    let expected: BTreeSet<String> = all
        .iter()
        .filter(|(_, name)| fold(name) == fold(first_name))
        .map(|(id, _)| id.clone())
        .collect();
    if requested.is_empty() || requested != expected {
        return Err(HaexError::PasswordsNotFound);
    }
    Ok(requested)
}

/// Renames a tag; the id stays. A name that another tag already has (by [`fold`]) is
/// `InvalidInput { exists }`; a change of case of the tag's own name is fine.
pub fn rename_tag(tx: &mut CrdtTransaction<'_>, id: &str, name: &str) -> Result<()> {
    let name = validate_name(name)?;
    let all: Vec<(String, String)> =
        tx.query_map("SELECT id, name FROM haex_passwords_tags", &[], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let Some((_, current)) = all.iter().find(|(tag, _)| tag == id) else {
        return Err(HaexError::PasswordsNotFound);
    };
    let wanted = fold(&name);
    if name_taken(&all, &wanted, &[id]) {
        return Err(HaexError::InvalidInput {
            reason: "exists".to_string(),
        });
    }
    if *current != name {
        tx.execute(
            "UPDATE haex_passwords_tags SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
    }
    Ok(())
}

/// Applies a rename to every id shown as one folded-name tag. Validation and conflict checking
/// happen before any row changes, so the displayed group cannot be split by an edit.
pub fn rename_tags(tx: &mut CrdtTransaction<'_>, ids: &[String], name: &str) -> Result<()> {
    let name = validate_name(name)?;
    let ids = checked_display_group(tx, ids)?;
    let all: Vec<(String, String)> =
        tx.query_map("SELECT id, name FROM haex_passwords_tags", &[], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let except: Vec<&str> = ids.iter().map(String::as_str).collect();
    if name_taken(&all, &fold(&name), &except) {
        return Err(HaexError::InvalidInput {
            reason: "exists".to_string(),
        });
    }
    for id in ids {
        tx.execute(
            "UPDATE haex_passwords_tags SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
    }
    Ok(())
}

/// Sets or clears the color of a tag.
pub fn set_color(tx: &mut CrdtTransaction<'_>, id: &str, color: Option<&str>) -> Result<()> {
    let changed = tx.execute(
        "UPDATE haex_passwords_tags SET color = ?1 WHERE id = ?2",
        params![color, id],
    )?;
    if changed == 0 {
        return Err(HaexError::PasswordsNotFound);
    }
    Ok(())
}

/// Sets the same color on every id shown as one folded-name tag.
pub fn set_colors(tx: &mut CrdtTransaction<'_>, ids: &[String], color: Option<&str>) -> Result<()> {
    let ids = checked_display_group(tx, ids)?;
    for id in ids {
        let changed = tx.execute(
            "UPDATE haex_passwords_tags SET color = ?1 WHERE id = ?2",
            params![color, id],
        )?;
        if changed == 0 {
            return Err(HaexError::PasswordsNotFound);
        }
    }
    Ok(())
}

/// Deletes a tag for every entry: the links go first, one by one (a remote delete is applied
/// without foreign keys, so every row needs its own marker), then the tag.
pub fn delete_tag(tx: &mut CrdtTransaction<'_>, id: &str) -> Result<()> {
    let links: Vec<String> = tx.query_map(
        "SELECT id FROM haex_passwords_item_tags WHERE tag_id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    for link in &links {
        tx.execute(
            "DELETE FROM haex_passwords_item_tags WHERE id = ?1",
            params![link],
        )?;
    }
    let removed = tx.execute("DELETE FROM haex_passwords_tags WHERE id = ?1", params![id])?;
    if removed == 0 {
        return Err(HaexError::PasswordsNotFound);
    }
    Ok(())
}

/// Deletes all ids represented by one folded-name tag, including each link's own marker.
pub fn delete_tags(tx: &mut CrdtTransaction<'_>, ids: &[String]) -> Result<()> {
    let ids = checked_display_group(tx, ids)?;
    for id in ids {
        delete_tag(tx, &id)?;
    }
    Ok(())
}

/// Merges the folded-name source group into the folded-name target group (spec 100): every entry
/// that carries a source tag carries the target afterwards (once) and the source group is gone.
/// The target keeps its color and its name, unless `name` gives the result another one: that name
/// follows the rules of a rename
/// (trimmed, not empty, at most [`MAX_TAG_NAME_CHARS`], not the name of a tag that stays), except
/// that the name of the source is free, as the source goes. The same tag, a tag that does not
/// exist or a refused name is reported before anything is written (`InvalidInput { same }`,
/// `PasswordsNotFound`, `InvalidInput { empty | too_long | exists }`).
///
/// ponytail: the merge reaches other devices as one group, so every entry that carried the source
/// when it ran keeps its tag. A change another device made before it synced (a link to the source,
/// or the same pair merged the other way round) is decided per row by the sync order, as a
/// concurrent delete of a tag is today; upgrade path is a synced merge record applied at open, like
/// `reconcile_tags`, which needs a migration and its own spec.
pub fn merge_tags(
    tx: &mut CrdtTransaction<'_>,
    source_ids: &[String],
    target_ids: &[String],
    name: Option<&str>,
) -> Result<()> {
    let source_ids = checked_display_group(tx, source_ids)?;
    let target_ids = checked_display_group(tx, target_ids)?;
    if source_ids.iter().any(|id| target_ids.contains(id)) {
        return Err(HaexError::InvalidInput {
            reason: "same".to_string(),
        });
    }
    let new_name = name.map(validate_name).transpose()?;
    let all: Vec<(String, String)> =
        tx.query_map("SELECT id, name FROM haex_passwords_tags", &[], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let find = |id: &str| all.iter().find(|(tag, _)| tag == id);
    let target_id = target_ids.iter().next().expect("nonempty target ids");
    let target_name = find(target_id).expect("target id was checked").1.clone();
    let mut except: Vec<&str> = source_ids.iter().map(String::as_str).collect();
    except.extend(target_ids.iter().map(String::as_str));
    if let Some(wanted) = &new_name {
        if name_taken(&all, &fold(wanted), &except) {
            return Err(HaexError::InvalidInput {
                reason: "exists".to_string(),
            });
        }
    }
    for source_id in source_ids {
        move_links(tx, &source_id, target_id)?;
        tx.execute(
            "DELETE FROM haex_passwords_tags WHERE id = ?1",
            params![source_id],
        )?;
    }
    if let Some(wanted) = new_name.filter(|wanted| wanted != &target_name) {
        for target_id in target_ids {
            tx.execute(
                "UPDATE haex_passwords_tags SET name = ?1 WHERE id = ?2",
                params![wanted, target_id],
            )?;
        }
    }
    Ok(())
}

/// Merges tags whose names are equal by [`fold`] but whose ids differ (a rename race, or a tag
/// renamed on one device and created again by name on another): the smallest id stays, the links
/// of the others move to it (a link id is derived, so a link that is already there is not doubled)
/// and the other tags go, each row with a marker of its own. Returns how many tags were removed;
/// running it again changes nothing.
///
/// ponytail: ceiling is that duplicates stay visible until the next open (the window merges equal
/// names for display meanwhile); upgrade path is an own `ApplyPolicy` in the sync of spec 024.
pub fn reconcile_tags(tx: &mut CrdtTransaction<'_>) -> Result<u32> {
    let all: Vec<(String, String)> = tx.query_map(
        "SELECT id, name FROM haex_passwords_tags ORDER BY id",
        &[],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut by_name: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for (id, name) in all {
        by_name.entry(fold(&name)).or_default().push(id);
    }
    let mut removed = 0;
    for ids in by_name.values().filter(|ids| ids.len() > 1) {
        let keep = &ids[0];
        for other in &ids[1..] {
            move_links(tx, other, keep)?;
            tx.execute(
                "DELETE FROM haex_passwords_tags WHERE id = ?1",
                params![other],
            )?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// Moves every link of the tag `from` to the tag `to`: each old link is deleted (a marker of its
/// own, a remote delete is applied without foreign keys) and the entry gets a link to `to` with the
/// derived id, unless it has one already, so no entry carries `to` twice. The tag row `from` stays
/// for the caller to delete. One rule for the merge of duplicate names and for the merge a user asks
/// for.
fn move_links(tx: &mut CrdtTransaction<'_>, from: &str, to: &str) -> Result<()> {
    let links: Vec<(String, String)> = tx.query_map(
        "SELECT id, item_id FROM haex_passwords_item_tags WHERE tag_id = ?1",
        params![from],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    for (link_id, item_id) in links {
        tx.execute(
            "DELETE FROM haex_passwords_item_tags WHERE id = ?1",
            params![link_id],
        )?;
        let already = tx
            .query_row(
                "SELECT COUNT(*) FROM haex_passwords_item_tags \
                 WHERE item_id = ?1 AND tag_id = ?2",
                params![item_id, to],
                |r| r.get::<_, i64>(0),
            )?
            .unwrap_or(0);
        if already == 0 {
            tx.execute(
                "INSERT INTO haex_passwords_item_tags (id, item_id, tag_id) \
                 VALUES (?1, ?2, ?3)",
                params![item_tag_id(&item_id, to).to_string(), item_id, to],
            )?;
        }
    }
    Ok(())
}

/// Adds and removes tags (by [`fold`]) on many entries at once and returns how many entries
/// changed. Missing tags are created; an entry that does not exist is `target_missing`.
pub fn bulk_set(
    tx: &mut CrdtTransaction<'_>,
    item_ids: &[String],
    add: &[String],
    remove: &[String],
) -> Result<u32> {
    let mut add_ids = Vec::new();
    for name in add {
        add_ids.push(get_or_create(tx, name)?);
    }
    let remove_folded: BTreeSet<String> = remove.iter().map(|name| fold(name)).collect();
    let mut changed = 0;
    for item in item_ids {
        let exists = tx
            .query_row(
                "SELECT COUNT(*) FROM haex_passwords_item_details WHERE id = ?1",
                params![item],
                |r| r.get::<_, i64>(0),
            )?
            .unwrap_or(0);
        if exists == 0 {
            return Err(HaexError::InvalidInput {
                reason: "target_missing".to_string(),
            });
        }
        let links: Vec<(String, String, String)> = tx.query_map(
            "SELECT it.id, it.tag_id, t.name FROM haex_passwords_item_tags it \
             JOIN haex_passwords_tags t ON t.id = it.tag_id WHERE it.item_id = ?1",
            params![item],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut touched = false;
        for (link, _, name) in &links {
            if remove_folded.contains(&fold(name)) {
                tx.execute(
                    "DELETE FROM haex_passwords_item_tags WHERE id = ?1",
                    params![link],
                )?;
                touched = true;
            }
        }
        for tag in &add_ids {
            if !links.iter().any(|(_, existing, _)| existing == tag) {
                tx.execute(
                    "INSERT INTO haex_passwords_item_tags (id, item_id, tag_id) VALUES (?1, ?2, ?3)",
                    params![item_tag_id(item, tag).to_string(), item, tag],
                )?;
                touched = true;
            }
        }
        if touched {
            changed += 1;
        }
    }
    Ok(changed)
}
