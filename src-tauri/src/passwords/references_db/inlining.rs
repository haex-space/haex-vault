//! Finds the entries that point at given sources and replaces those placeholders with the source's value, used when a source is deleted or copied away.

use super::super::model_references::ReferenceUsage;
use super::super::references::{find, replace, Field};
use super::super::{clock, snapshots};
use super::{raw_value, resolve_value, stored_texts, Reader};
use crate::error::Result;
use crate::storage::query::Query;
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use std::collections::{BTreeSet, HashSet};

/// The entries (not among `sources`) whose text fields hold a placeholder on one of `sources`.
pub(super) fn targets(
    q: &mut impl Query,
    sources: &[String],
) -> Result<Vec<(String, BTreeSet<String>)>> {
    let source_set: HashSet<&str> = sources.iter().map(String::as_str).collect();
    let mut out: Vec<(String, BTreeSet<String>)> = Vec::new();
    for source in sources {
        let pattern = format!("%{{${source}:%");
        let candidates = q.query_map(
            "SELECT id FROM haex_passwords_item_details \
             WHERE username LIKE ?1 OR password LIKE ?1 OR url LIKE ?1 OR note LIKE ?1 \
             UNION SELECT item_id FROM haex_passwords_item_key_values WHERE value LIKE ?1",
            params![pattern],
            |r| r.get::<_, String>(0),
        )?;
        for candidate in candidates {
            if source_set.contains(candidate.as_str()) {
                continue;
            }
            // The LIKE is a prefilter; only a real placeholder counts.
            let Some(texts) = stored_texts(q, &candidate)? else {
                continue;
            };
            let points_here = texts.all_texts().any(|text| {
                find(text)
                    .iter()
                    .any(|hit| hit.item_id == source.to_ascii_lowercase())
            });
            if !points_here {
                continue;
            }
            match out.iter_mut().find(|(id, _)| *id == candidate) {
                Some((_, hits)) => {
                    hits.insert(source.clone());
                }
                None => out.push((candidate, BTreeSet::from([source.clone()]))),
            }
        }
    }
    Ok(out)
}

/// How many other entries point at each of `sources` (FR-048, research R12), and how many links
/// to its passkeys other entries hold (research R6; they drop with it).
pub fn targets_of(q: &mut impl Query, sources: &[String]) -> Result<Vec<ReferenceUsage>> {
    let found = targets(q, sources)?;
    let links = super::super::passkey_links::links_to_items(q, sources)?;
    Ok(sources
        .iter()
        .map(|source| ReferenceUsage {
            item_id: source.clone(),
            target_items: u32::try_from(
                found
                    .iter()
                    .filter(|(_, hits)| hits.contains(source))
                    .count(),
            )
            .unwrap_or(u32::MAX),
            passkey_links: links.get(source).copied().unwrap_or(0),
        })
        .collect())
}

/// `text` with every placeholder on one of `sources` replaced by its value for the user. A
/// placeholder whose chain does not resolve (a source further on is gone, or a cycle that came by
/// sync) takes the raw value of the source instead, so it does not point at a deleted entry; only a
/// placeholder whose own source field is already missing stays. `None` when nothing changed.
pub(super) fn inline_text(
    q: &mut impl Query,
    sources: &HashSet<String>,
    item_id: &str,
    field: Field,
    text: &str,
) -> Result<Option<String>> {
    let found = find(text);
    if !found.iter().any(|hit| sources.contains(&hit.item_id)) {
        return Ok(None);
    }
    let mut values = Vec::with_capacity(found.len());
    for hit in &found {
        let original = text[hit.start..hit.end].to_string();
        if !sources.contains(&hit.item_id) {
            values.push(original);
            continue;
        }
        match resolve_value(q, Reader::user(), item_id, field.clone(), &original)? {
            Ok(value) => values.push(value.to_string()),
            Err(_) => values.push(raw_value(q, &hit.item_id, &hit.kind)?.unwrap_or(original)),
        }
    }
    let next = replace(text, &found, &values);
    Ok((next != text).then_some(next))
}

/// Replaces in every entry that points at `sources` each such placeholder by today's value for the
/// user, and takes a state of each changed entry (research R12). Runs in the transaction that then
/// deletes the sources, so a deleted source leaves no placeholder behind unless the value it pointed
/// at was already missing (see [`inline_text`]). Returns the number of entries changed.
pub fn inline_all(tx: &mut CrdtTransaction<'_>, sources: &[String]) -> Result<u32> {
    let source_set: HashSet<String> = sources.iter().map(|s| s.to_ascii_lowercase()).collect();
    let mut changed = 0u32;
    for (target, _) in targets(tx, sources)? {
        let Some(texts) = stored_texts(tx, &target)? else {
            continue;
        };
        let mut touched = false;
        for (column, field, text) in [
            ("username", Field::Username, &texts.username),
            ("password", Field::Password, &texts.password),
            ("url", Field::Url, &texts.url),
            ("note", Field::Note, &texts.note),
        ] {
            let Some(text) = text else { continue };
            if let Some(next) = inline_text(tx, &source_set, &target, field, text)? {
                // `column` is one of the four literals above, never input.
                let sql =
                    format!("UPDATE haex_passwords_item_details SET {column} = ?1 WHERE id = ?2");
                tx.execute(&sql, params![next, target])?;
                touched = true;
            }
        }
        let fields = tx.query_map(
            "SELECT id, key, value FROM haex_passwords_item_key_values WHERE item_id = ?1",
            params![target],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                ))
            },
        )?;
        for (id, key, value) in fields {
            // A row without a key cannot be reached by a placeholder; an empty key stands for it.
            let field = Field::Extra(key.unwrap_or_default());
            if let Some(next) = inline_text(tx, &source_set, &target, field, &value)? {
                tx.execute(
                    "UPDATE haex_passwords_item_key_values SET value = ?1, updated_at = ?2 \
                     WHERE id = ?3",
                    params![next, clock::now(), id],
                )?;
                touched = true;
            }
        }
        if touched {
            let previous = tx
                .query_row(
                    "SELECT updated_at FROM haex_passwords_item_details WHERE id = ?1",
                    params![target],
                    |r| r.get::<_, Option<String>>(0),
                )?
                .flatten();
            tx.execute(
                "UPDATE haex_passwords_item_details SET updated_at = ?1 WHERE id = ?2",
                params![clock::now_after(previous.as_deref()), target],
            )?;
            snapshots::take_snapshot(tx, &target)?;
            changed += 1;
        }
    }
    Ok(changed)
}

/// The ids of the entries in these folders and every folder below them.
pub fn items_in_groups(q: &mut impl Query, group_ids: &[String]) -> Result<Vec<String>> {
    let mut items = Vec::new();
    for group in group_ids {
        items.extend(q.query_map(
            "WITH RECURSIVE below(id) AS ( \
               SELECT ?1 \
               UNION \
               SELECT g.id FROM haex_passwords_groups g JOIN below b ON g.parent_id = b.id) \
             SELECT gi.item_id FROM haex_passwords_group_items gi JOIN below b ON b.id = gi.group_id",
            params![group],
            |r| r.get::<_, String>(0),
        )?);
    }
    Ok(items)
}
