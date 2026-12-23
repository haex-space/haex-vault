//! Merging a group of duplicates into its winner (spec 119 FR-004, FR-005, FR-013).
//!
//! One transaction per group moves the winner's missing values, fills its empty head fields, unites
//! groups, re-points cards and phone links, and carries targets over. A loser becomes a hidden
//! redirect row instead of being deleted: an offline phone can then resolve a mapping created before
//! it learned about the merge. Moved rows keep their ids and positions, so two devices that do the
//! same work agree by last-writer-wins.

use std::collections::{BTreeMap, BTreeSet};

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

use super::groups::Group;
use super::keys::{name_key, phone_digits, phones_match};
use crate::contacts::ids::NS_CONTACTS;
use crate::contacts::kinds::{EMAIL, PHONE};
use crate::contacts::model::{Contact, Head, Value};
use crate::contacts::redirects::MERGED_INTO_KIND;
use crate::contacts::store::{self, HEAD_COLUMNS};
use crate::contacts::targets;
use crate::error::{HaexError, Result};

/// Merges every loser of `group` into its winner.
pub fn merge_group(tx: &mut CrdtTransaction<'_>, group: &Group, now: &str) -> Result<()> {
    for loser in &group.losers {
        merge_one(tx, &group.winner, loser, now)?;
    }
    store::touch(tx, &group.winner, now)
}

fn merge_one(tx: &mut CrdtTransaction<'_>, winner: &str, loser: &str, now: &str) -> Result<()> {
    // A loser another device merged already is hidden: nothing left to do.
    let from = match store::load_stored(tx, loser) {
        Ok(from) => from,
        Err(HaexError::ContactsNotFound) => return Ok(()),
        Err(error) => return Err(error),
    };
    let into = store::load_stored(tx, winner)?;

    validate_card_vaults(tx, winner, loser)?;
    validate_head(&into.head, &from.head, loser)?;

    let dropped = move_values(tx, winner, &into.values, &from.values)?;
    follow_dropped_values(tx, loser, &dropped)?;
    fill_head(tx, winner, loser, &into.head, &from.head)?;
    if into.photo.is_none() {
        if let Some(photo) = from.photo.as_deref() {
            store::set_photo(tx, winner, Some(photo))?;
        }
    }
    unite_groups(tx, winner, &into, &from)?;
    for table in ["haex_contacts_cards", "haex_contacts_phone_links"] {
        tx.execute(
            &format!("UPDATE {table} SET contact_id = ?1 WHERE contact_id = ?2"),
            params![winner, loser],
        )?;
    }
    for target in &from.targets {
        // A target synced from another device can name a phone this device has no row for: the
        // foreign key of the new target would fail and take the whole merge with it. Such a
        // target does nothing here, so it is not carried over (it goes with the loser's rows).
        if !into.targets.iter().any(|own| own.device == target.device)
            && device_is_known(tx, &target.device)?
        {
            targets::set(
                tx,
                winner,
                &target.device,
                (&target.account_type, &target.account_name),
            )?;
        }
    }
    retire_loser(tx, winner, loser, now)
}

fn device_is_known(tx: &mut CrdtTransaction<'_>, device: &str) -> Result<bool> {
    let found: Vec<i64> = tx.query_map(
        "SELECT 1 FROM known_devices WHERE vault_device_uuid = ?1",
        params![device],
        |row| row.get(0),
    )?;
    Ok(!found.is_empty())
}

fn retire_loser(tx: &mut CrdtTransaction<'_>, winner: &str, loser: &str, now: &str) -> Result<()> {
    for column in HEAD_COLUMNS {
        store::set_head(tx, loser, column, None)?;
    }
    store::set_photo(tx, loser, None)?;
    tx.execute(
        "DELETE FROM haex_contacts_values WHERE contact_id = ?1",
        params![loser],
    )?;
    tx.execute(
        "DELETE FROM haex_contacts_group_members WHERE contact_id = ?1",
        params![loser],
    )?;
    tx.execute(
        "DELETE FROM haex_contacts_targets WHERE contact_id = ?1",
        params![loser],
    )?;
    tx.execute(
        "DELETE FROM haex_contacts_phone_issues WHERE contact_id = ?1",
        params![loser],
    )?;
    let marker_id =
        Uuid::new_v5(&NS_CONTACTS, format!("merged-into:{loser}").as_bytes()).to_string();
    store::insert_value_as(tx, &marker_id, loser, (MERGED_INTO_KIND, "", winner), 0)?;
    store::touch(tx, loser, now)
}

/// Whether two values of `kind` say the same thing.
fn same_value(kind: &str, a: &str, b: &str) -> bool {
    if kind == PHONE {
        let (a, b) = (phone_digits(a), phone_digits(b));
        return a == b || phones_match(&a, &b);
    }
    if kind == EMAIL {
        return a.trim().eq_ignore_ascii_case(b.trim());
    }
    a == b
}

/// A merge must not combine cards that identify different vaults on one contact.
fn validate_card_vaults(tx: &mut CrdtTransaction<'_>, winner: &str, loser: &str) -> Result<()> {
    let vaults: BTreeSet<String> = tx
        .query_map(
            "SELECT DISTINCT vault_pubkey FROM haex_contacts_cards WHERE contact_id IN (?1, ?2)",
            params![winner, loser],
            |row| row.get(0),
        )?
        .into_iter()
        .collect();
    if vaults.len() > 1 {
        return Err(HaexError::ContactsInvalid {
            reason: "contacts from different vaults cannot be merged".into(),
        });
    }
    Ok(())
}

/// Moves the values of the loser the winner does not have, behind its own of that kind.
fn move_values(
    tx: &mut CrdtTransaction<'_>,
    winner: &str,
    have: &[Value],
    from: &[Value],
) -> Result<BTreeMap<String, String>> {
    let mut held: Vec<(String, String, String)> = have
        .iter()
        .map(|value| (value.kind.clone(), value.value.clone(), value.id.clone()))
        .collect();
    let mut dropped = BTreeMap::new();
    let mut next: BTreeMap<String, i64> = BTreeMap::new();
    for value in have {
        let slot = next.entry(value.kind.clone()).or_insert(0);
        *slot = (*slot).max(value.position + 1);
    }
    for value in from {
        if let Some((_, _, equal)) = held
            .iter()
            .find(|(kind, text, _)| *kind == value.kind && same_value(kind, text, &value.value))
        {
            dropped.insert(value.id.clone(), equal.clone());
            continue;
        }
        let position = next.entry(value.kind.clone()).or_insert(0);
        tx.execute(
            "UPDATE haex_contacts_values SET contact_id = ?1, position = ?2 WHERE id = ?3",
            params![winner, *position, value.id],
        )?;
        *position += 1;
        held.push((value.kind.clone(), value.value.clone(), value.id.clone()));
    }
    Ok(dropped)
}

/// A raw contact of the loser says which data row holds which value (spec 051 R6). A value that
/// went away because the winner holds an equal one must still be there for that row: otherwise
/// the next run reads the row as deleted in HaexVault and deletes it on the phone.
fn follow_dropped_values(
    tx: &mut CrdtTransaction<'_>,
    loser: &str,
    dropped: &BTreeMap<String, String>,
) -> Result<()> {
    if dropped.is_empty() {
        return Ok(());
    }
    let links: Vec<(String, String)> = tx.query_map(
        "SELECT id, base FROM haex_contacts_phone_links WHERE contact_id = ?1",
        params![loser],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    for (id, base) in links {
        let Ok(mut base) = serde_json::from_str::<serde_json::Value>(&base) else {
            continue;
        };
        let mut changed = false;
        if let Some(mapping) = base.get_mut("mapping").and_then(|m| m.as_object_mut()) {
            for target in mapping.values_mut() {
                if let Some(equal) = target.as_str().and_then(|text| dropped.get(text)) {
                    *target = serde_json::Value::String(equal.clone());
                    changed = true;
                }
            }
        }
        if let Some(values) = base.get_mut("haexValues").and_then(|m| m.as_object_mut()) {
            for (old, equal) in dropped {
                if let Some(entry) = values.remove(old) {
                    values.entry(equal.clone()).or_insert(entry);
                    changed = true;
                }
            }
        }
        if changed {
            tx.execute(
                "UPDATE haex_contacts_phone_links SET base = ?1 WHERE id = ?2",
                params![base.to_string(), id],
            )?;
        }
    }
    Ok(())
}

/// The head fields in the order of [`HEAD_COLUMNS`], blank ones as `None`.
fn fields(head: &Head) -> [Option<&str>; 10] {
    [
        &head.display_name,
        &head.given_name,
        &head.family_name,
        &head.middle_name,
        &head.name_prefix,
        &head.name_suffix,
        &head.nickname,
        &head.organization,
        &head.job_title,
        &head.note,
    ]
    .map(|field| field.as_deref().filter(|text| !text.trim().is_empty()))
}

/// The most a note holds (spec 051 FR-005 limit of the field).
const NOTE_LIMIT: usize = 64 * 1024;

/// An empty field of the winner takes the loser's. A different value stays with the winner and is
/// appended to its note as a line with the field name and the loser's id, so no text is lost and a
/// second pass over the same loser finds its line and adds nothing (spec 119 FR-004).
fn fill_head(
    tx: &mut CrdtTransaction<'_>,
    winner: &str,
    loser: &str,
    into: &Head,
    from: &Head,
) -> Result<()> {
    validate_head(into, from, loser)?;
    let (mine, theirs) = (fields(into), fields(from));
    let note_at = HEAD_COLUMNS.len() - 1;
    let mut extra: Vec<String> = Vec::new();
    for (index, column) in HEAD_COLUMNS.iter().enumerate() {
        match (mine[index], theirs[index]) {
            (None, Some(text)) if index < note_at => {
                store::set_head(tx, winner, column, Some(text))?
            }
            (Some(own), Some(text)) if index < note_at && name_key(own) != name_key(text) => {
                extra.push(format!("{column}: {text} (contact {loser})"));
            }
            (Some(own), Some(text)) if index == note_at && !own.contains(text) => {
                extra.push(format!("{column}: {text} (contact {loser})"));
            }
            _ => {}
        }
    }
    let mut note = mine[note_at]
        .map(str::to_owned)
        .or_else(|| theirs[note_at].map(str::to_owned));
    let own = note.clone().unwrap_or_default();
    extra.retain(|line| !own.contains(line.as_str()));
    if !extra.is_empty() {
        let joined = match note.as_deref() {
            Some(own) => format!("{own}\n\n{}", extra.join("\n")),
            None => extra.join("\n"),
        };
        note = Some(joined);
    }
    if note.as_deref() != mine[note_at] {
        store::set_head(tx, winner, "note", note.as_deref())?;
    }
    Ok(())
}

fn validate_head(into: &Head, from: &Head, loser: &str) -> Result<()> {
    let (mine, theirs) = (fields(into), fields(from));
    let note_at = HEAD_COLUMNS.len() - 1;
    let own = mine[note_at].unwrap_or_default();
    let mut extra = Vec::new();
    for (index, column) in HEAD_COLUMNS.iter().enumerate() {
        match (mine[index], theirs[index]) {
            (Some(current), Some(text))
                if index < note_at && name_key(current) != name_key(text) =>
            {
                extra.push(format!("{column}: {text} (contact {loser})"));
            }
            (Some(current), Some(text)) if index == note_at && !current.contains(text) => {
                extra.push(format!("{column}: {text} (contact {loser})"));
            }
            _ => {}
        }
    }
    extra.retain(|line| !own.contains(line.as_str()));
    let joined_len = if extra.is_empty() {
        own.len()
    } else if own.is_empty() {
        extra.join("\n").len()
    } else {
        own.len() + 2 + extra.join("\n").len()
    };
    if joined_len > NOTE_LIMIT {
        return Err(HaexError::ContactsInvalid {
            reason: "merged contact details exceed the note limit; no contact was changed".into(),
        });
    }
    Ok(())
}

fn unite_groups(
    tx: &mut CrdtTransaction<'_>,
    winner: &str,
    into: &Contact,
    from: &Contact,
) -> Result<()> {
    let united: BTreeSet<String> = into
        .groups
        .iter()
        .chain(&from.groups)
        .map(|group| group.id.clone())
        .collect();
    if united.len() != into.groups.len() {
        store::set_groups(tx, winner, &united)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "merge_unknown_phone_tests.rs"]
mod unknown_phone_tests;
