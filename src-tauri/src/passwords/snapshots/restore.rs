//! Makes a history state the current one again, with its custom fields and attachments.

use super::super::model::{Patch, RestoreOutcome};
use super::super::sets::Sets;
use super::super::snapshots_pass::{self};
use super::super::{binaries, clock, tags};
use super::{build_current, one_row, take_snapshot, SnapshotAttachment, SnapshotKeyValue};
use crate::error::{HaexError, Result};
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

pub(super) fn text_patch(value: &Option<String>) -> Patch<String> {
    match value {
        Some(text) => Patch::Set(text.clone()),
        None => Patch::Clear,
    }
}

pub(super) fn number_patch(value: Option<u32>) -> Patch<i64> {
    match value {
        Some(number) => Patch::Set(i64::from(number)),
        None => Patch::Clear,
    }
}

/// Makes a state the current one if the entry still has the token `expected_updated_at`
/// (`PasswordsConflict { changed | deleted }` otherwise): the fields, the tags by name, the custom
/// fields and the attachments (re-linked by hash and name; one whose binary data is gone is
/// skipped and reported). The folder stays. The result is a new state of its own, so the state it
/// replaces is kept.
pub fn restore(
    tx: &mut CrdtTransaction<'_>,
    item_id: &str,
    snapshot_id: &str,
    expected_updated_at: &str,
) -> Result<RestoreOutcome> {
    let current = tx
        .query_row(
            "SELECT updated_at FROM haex_passwords_item_details WHERE id = ?1",
            params![item_id],
            |r| r.get::<_, Option<String>>(0),
        )?
        .ok_or_else(|| HaexError::PasswordsConflict {
            reason: "deleted".to_string(),
        })?;
    if current.as_deref() != Some(expected_updated_at) {
        return Err(HaexError::PasswordsConflict {
            reason: "changed".to_string(),
        });
    }
    let row = one_row(tx, snapshot_id)?;
    if row.item_id != item_id {
        return Err(HaexError::PasswordsNotFound);
    }
    let data = row.data;

    let stored = build_current(tx, item_id)?
        .map(|(state, _)| state)
        .ok_or(HaexError::PasswordsNotFound)?;
    let mut sets = Sets::default();
    sets.text("title", &stored.title, &text_patch(&data.title));
    sets.text("username", &stored.username, &text_patch(&data.username));
    sets.text("password", &stored.password, &text_patch(&data.password));
    sets.text("url", &stored.url, &text_patch(&data.url));
    sets.text("note", &stored.note, &text_patch(&data.note));
    sets.text("icon", &stored.icon, &text_patch(&data.icon));
    sets.text("color", &stored.color, &text_patch(&data.color));
    sets.text(
        "expires_at",
        &stored.expires_at,
        &text_patch(&data.expires_at),
    );
    sets.text(
        "otp_secret",
        &stored.otp_secret,
        &text_patch(&data.otp_secret),
    );
    sets.text(
        "otp_algorithm",
        &stored.otp_algorithm,
        &text_patch(&data.otp_algorithm),
    );
    sets.number(
        "otp_digits",
        stored.otp_digits.map(i64::from),
        &number_patch(data.otp_digits),
    );
    sets.number(
        "otp_period",
        stored.otp_period.map(i64::from),
        &number_patch(data.otp_period),
    );
    let aliases = data.autofill_aliases.as_ref().map(|value| match value {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    });
    let stored_aliases = stored.autofill_aliases.as_ref().map(|value| match value {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    });
    sets.text("autofill_aliases", &stored_aliases, &text_patch(&aliases));
    let token = clock::now_after(current.as_deref());
    sets.push("updated_at", token.clone());
    sets.execute(tx, "haex_passwords_item_details", "id", item_id)?;

    tags::set_item_tags(tx, item_id, &data.tag_names)?;
    restore_key_values(tx, item_id, &data.key_values, &token)?;
    // A pass gets its typed fields and codes back; the parent and the folder stay.
    if let (Some(wanted), Some(_)) = (&data.pass, &stored.pass) {
        snapshots_pass::restore(tx, item_id, wanted)?;
    }
    let skipped = restore_attachments(tx, item_id, &data.attachments)?;
    take_snapshot(tx, item_id)?;
    Ok(RestoreOutcome {
        updated_at: token,
        skipped_attachments: skipped,
    })
}

/// Makes the custom fields those of the state; a field of the same name keeps its row.
pub(super) fn restore_key_values(
    tx: &mut CrdtTransaction<'_>,
    item_id: &str,
    wanted: &[SnapshotKeyValue],
    now: &str,
) -> Result<()> {
    let mut existing: Vec<(String, Option<String>, Option<String>)> = tx.query_map(
        "SELECT id, key, value FROM haex_passwords_item_key_values WHERE item_id = ?1 ORDER BY rowid",
        params![item_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    for field in wanted {
        let at = existing.iter().position(|(_, key, _)| *key == field.key);
        match at {
            Some(index) => {
                let (id, _, value) = existing.remove(index);
                if value != field.value {
                    tx.execute(
                        "UPDATE haex_passwords_item_key_values SET value = ?1, updated_at = ?2 WHERE id = ?3",
                        params![field.value, now, id],
                    )?;
                }
            }
            None => {
                tx.execute(
                    "INSERT INTO haex_passwords_item_key_values (id, item_id, key, value, updated_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![Uuid::new_v4().to_string(), item_id, field.key, field.value, now],
                )?;
            }
        }
    }
    for (id, _, _) in existing {
        tx.execute(
            "DELETE FROM haex_passwords_item_key_values WHERE id = ?1",
            params![id],
        )?;
    }
    Ok(())
}

/// Makes the attachments those of the state: links by hash and name, missing binary data skipped.
pub(super) fn restore_attachments(
    tx: &mut CrdtTransaction<'_>,
    item_id: &str,
    wanted: &[SnapshotAttachment],
) -> Result<Vec<String>> {
    let existing: Vec<(String, String, String)> = tx.query_map(
        "SELECT id, binary_hash, file_name FROM haex_passwords_item_binaries WHERE item_id = ?1",
        params![item_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut skipped = Vec::new();
    let mut keep = Vec::new();
    for attachment in wanted {
        if let Some((id, _, _)) = existing.iter().find(|(_, hash, name)| {
            *hash == attachment.binary_hash && *name == attachment.file_name
        }) {
            keep.push(id.clone());
            continue;
        }
        let present = tx
            .query_row(
                "SELECT COUNT(*) FROM haex_passwords_binaries WHERE hash = ?1",
                params![attachment.binary_hash],
                |r| r.get::<_, i64>(0),
            )?
            .unwrap_or(0)
            > 0;
        if !present {
            skipped.push(attachment.file_name.clone());
            continue;
        }
        tx.execute(
            "INSERT INTO haex_passwords_item_binaries (id, item_id, binary_hash, file_name) \
             VALUES (?1, ?2, ?3, ?4)",
            params![
                Uuid::new_v4().to_string(),
                item_id,
                attachment.binary_hash,
                attachment.file_name
            ],
        )?;
        binaries::clear_orphan_mark(tx, &attachment.binary_hash)?;
    }
    for (id, hash, _) in existing.iter().filter(|(id, _, _)| !keep.contains(id)) {
        tx.execute(
            "DELETE FROM haex_passwords_item_binaries WHERE id = ?1",
            params![id],
        )?;
        binaries::mark_if_unreferenced(tx, hash)?;
    }
    Ok(skipped)
}
