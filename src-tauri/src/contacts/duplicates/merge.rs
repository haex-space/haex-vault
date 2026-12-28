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
use crate::contacts::service::MAX_NOTE_BYTES;
use crate::contacts::share::merge::set_in;
use crate::contacts::store::{self, HEAD_COLUMNS};
use crate::contacts::targets;
use crate::error::{HaexError, Result};
use crate::storage::query::Query;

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

    validate_card_vaults(tx, &[winner, loser])?;
    // Fails before anything is written.
    absorb(&mut into.head.clone(), &from.head, loser)?;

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
fn validate_card_vaults(q: &mut impl Query, contacts: &[&str]) -> Result<()> {
    let mut vaults = BTreeSet::new();
    for &contact in contacts {
        vaults.extend(q.query_map(
            "SELECT DISTINCT vault_pubkey FROM haex_contacts_cards WHERE contact_id = ?1",
            params![contact],
            |row| row.get::<_, String>(0),
        )?);
    }
    if vaults.len() > 1 {
        return Err(HaexError::ContactsInvalid {
            reason: "contacts from different vaults cannot be merged".into(),
        });
    }
    Ok(())
}

/// Whether [`merge_group`] takes this group: its contacts name one vault at most, and what differs
/// fits into the winner's note. Writes nothing.
pub fn check_group(q: &mut impl Query, group: &Group) -> Result<()> {
    let members: Vec<&str> = std::iter::once(&group.winner)
        .chain(&group.losers)
        .map(String::as_str)
        .collect();
    validate_card_vaults(q, &members)?;
    let mut head = store::load_stored(q, &group.winner)?.head;
    for loser in &group.losers {
        match store::load_stored(q, loser) {
            Ok(from) => absorb(&mut head, &from.head, loser)?,
            Err(HaexError::ContactsNotFound) => {}
            Err(error) => return Err(error),
        }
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

/// An empty field of the winner takes the loser's. A different value stays with the winner and is
/// appended to its note as a line with the field name and the loser's id, so no text is lost and a
/// second pass over the same loser finds its line and adds nothing (spec 119 FR-004).
fn absorb(into: &mut Head, from: &Head, loser: &str) -> Result<()> {
    let mine = fields(into).map(|field| field.map(str::to_owned));
    let theirs = fields(from);
    let note_at = HEAD_COLUMNS.len() - 1;
    let mut next = mine.clone();
    let mut extra: Vec<String> = Vec::new();
    for (index, column) in HEAD_COLUMNS.iter().enumerate() {
        match (mine[index].as_deref(), theirs[index]) {
            (None, Some(text)) => next[index] = Some(text.to_owned()),
            (Some(own), Some(text)) if index < note_at && name_key(own) != name_key(text) => {
                extra.push(format!("{column}: {text} (contact {loser})"));
            }
            (Some(own), Some(text)) if index == note_at && !own.contains(text) => {
                extra.push(format!("{column}: {text} (contact {loser})"));
            }
            _ => {}
        }
    }
    let mut note = next[note_at].take();
    let own = note.clone().unwrap_or_default();
    extra.retain(|line| !own.contains(line.as_str()));
    if !extra.is_empty() {
        let joined = match note.as_deref() {
            Some(own) => format!("{own}\n\n{}", extra.join("\n")),
            None => extra.join("\n"),
        };
        note = Some(joined);
    }
    if note.as_deref().map_or(0, str::len) > MAX_NOTE_BYTES {
        return Err(HaexError::ContactsInvalid {
            reason: "merged contact details exceed the note limit; no contact was changed".into(),
        });
    }
    next[note_at] = note;
    // A field only ever gains text, so there is none to empty.
    for (column, (new, old)) in HEAD_COLUMNS.iter().zip(next.into_iter().zip(mine)) {
        match new {
            Some(text) if old.as_ref() != Some(&text) => set_in(into, column, text),
            _ => {}
        }
    }
    Ok(())
}

/// Writes to the winner what [`absorb`] takes from the loser.
fn fill_head(
    tx: &mut CrdtTransaction<'_>,
    winner: &str,
    loser: &str,
    into: &Head,
    from: &Head,
) -> Result<()> {
    let mut next = into.clone();
    absorb(&mut next, from, loser)?;
    for ((column, old), new) in HEAD_COLUMNS.iter().zip(fields(into)).zip(fields(&next)) {
        if old != new {
            store::set_head(tx, winner, column, new)?;
        }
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
