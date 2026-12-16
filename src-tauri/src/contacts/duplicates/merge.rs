//! Merging a group of duplicates into its winner (spec 119 FR-004, FR-005, FR-013).
//!
//! One transaction per group, in this order: the values the winner lacks move over, empty head
//! fields fill from the losers, groups unite, cards and phone links are re-pointed, the phone
//! targets of the losers become the winner's, and only then a loser is deleted. A phone link keeps
//! its row (its id comes from the phone and the raw contact), so the phone's next run finds its raw
//! contacts under the winner and deletes nothing. Moved rows keep their ids and the position
//! follows from the order of the data, so two devices that merge the same group write the same
//! rows.

use std::collections::{BTreeMap, BTreeSet};

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;

use super::groups::Group;
use super::keys::{name_key, phone_digits, phones_match};
use crate::contacts::kinds::{EMAIL, PHONE};
use crate::contacts::model::{Contact, Head, Value};
use crate::contacts::store::{self, HEAD_COLUMNS};
use crate::contacts::targets;
use crate::error::{HaexError, Result};

/// Merges every loser of `group` into its winner.
pub fn merge_group(tx: &mut CrdtTransaction<'_>, group: &Group, now: &str) -> Result<()> {
    for loser in &group.losers {
        merge_one(tx, &group.winner, loser)?;
    }
    store::touch(tx, &group.winner, now)
}

fn merge_one(tx: &mut CrdtTransaction<'_>, winner: &str, loser: &str) -> Result<()> {
    // A loser another device merged already is gone: nothing left to do.
    let from = match store::load(tx, loser) {
        Ok(from) => from,
        Err(HaexError::ContactsNotFound) => return Ok(()),
        Err(error) => return Err(error),
    };
    let into = store::load(tx, winner)?;

    move_values(tx, winner, &into.values, &from.values)?;
    fill_head(tx, winner, &into.head, &from.head)?;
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
        if !into.targets.iter().any(|own| own.device == target.device) {
            targets::set(
                tx,
                winner,
                &target.device,
                (&target.account_type, &target.account_name),
            )?;
        }
    }
    // What is left of the loser (equal values, its issues) goes with it.
    store::delete(tx, loser)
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
    name_key(a) == name_key(b)
}

/// Moves the values of the loser the winner does not have, behind its own of that kind.
fn move_values(
    tx: &mut CrdtTransaction<'_>,
    winner: &str,
    have: &[Value],
    from: &[Value],
) -> Result<()> {
    let mut held: Vec<(String, String)> = have
        .iter()
        .map(|value| (value.kind.clone(), value.value.clone()))
        .collect();
    let mut next: BTreeMap<String, i64> = BTreeMap::new();
    for value in have {
        let slot = next.entry(value.kind.clone()).or_insert(0);
        *slot = (*slot).max(value.position + 1);
    }
    for value in from {
        if held
            .iter()
            .any(|(kind, text)| *kind == value.kind && same_value(kind, text, &value.value))
        {
            continue;
        }
        let position = next.entry(value.kind.clone()).or_insert(0);
        tx.execute(
            "UPDATE haex_contacts_values SET contact_id = ?1, position = ?2 WHERE id = ?3",
            params![winner, *position, value.id],
        )?;
        *position += 1;
        held.push((value.kind.clone(), value.value.clone()));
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
/// written into its note, so no text is lost.
fn fill_head(tx: &mut CrdtTransaction<'_>, winner: &str, into: &Head, from: &Head) -> Result<()> {
    let (mine, theirs) = (fields(into), fields(from));
    let note_at = HEAD_COLUMNS.len() - 1;
    let mut extra: Vec<String> = Vec::new();
    for (index, column) in HEAD_COLUMNS.iter().enumerate().take(note_at) {
        match (mine[index], theirs[index]) {
            (None, Some(text)) => store::set_head(tx, winner, column, Some(text))?,
            (Some(own), Some(text)) if name_key(own) != name_key(text) => {
                extra.push(format!("{column}: {text}"));
            }
            _ => {}
        }
    }
    let mut note = mine[note_at].map(str::to_owned);
    if let Some(text) = theirs[note_at] {
        match note.as_deref() {
            None => note = Some(text.to_owned()),
            Some(own) if !own.contains(text) => extra.insert(0, text.to_owned()),
            Some(_) => {}
        }
    }
    if !extra.is_empty() {
        let joined = match note.as_deref() {
            Some(own) => format!("{own}\n\n{}", extra.join("\n")),
            None => extra.join("\n"),
        };
        if joined.len() <= NOTE_LIMIT {
            note = Some(joined);
        }
    }
    if note.as_deref() != mine[note_at] {
        store::set_head(tx, winner, "note", note.as_deref())?;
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
