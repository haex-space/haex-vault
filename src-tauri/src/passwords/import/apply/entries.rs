//! Writes one imported entry with its OTP columns, folder link, history states and attachments.

use super::super::{ImportAttachment, ImportItem, ImportState, Problem};
use super::{icon_text, ItemOutcome, Job};
use crate::error::{HaexError, Result};
use crate::passwords::model::AttentionKind;
use crate::passwords::passkeys::{self, InsertOutcome};
use crate::passwords::snapshots::{SnapshotAttachment, SnapshotData};
use crate::passwords::{binaries, clock, tags, totp, TRASH_GROUP_ID};
use crate::sync::row_ids::row_id_sql;
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use std::collections::HashMap;
use uuid::Uuid;

/// The current state of an entry in the columns of `item_details`: a valid TOTP in its normal
/// form, an invalid one exactly as found (R12 point 9).
pub(super) fn otp_columns(item: &ImportItem) -> (Option<String>, i64, i64, String) {
    let Some(raw) = item.otp_raw.as_deref().filter(|r| !r.trim().is_empty()) else {
        return (None, 6, 30, "SHA1".to_string());
    };
    match totp::resolve(
        raw,
        item.otp_digits,
        item.otp_period,
        item.otp_algorithm.as_deref(),
    ) {
        Ok(params) => (
            Some(params.normalised_secret().to_string()),
            i64::from(params.digits),
            i64::from(params.period),
            params.algorithm.as_str().to_string(),
        ),
        Err(_) => (
            Some(raw.to_string()),
            item.otp_digits.unwrap_or(6),
            item.otp_period.unwrap_or(30),
            item.otp_algorithm
                .clone()
                .unwrap_or_else(|| "SHA1".to_string()),
        ),
    }
}

pub(super) fn write_item(
    tx: &mut CrdtTransaction<'_>,
    item: &ImportItem,
    group_ids: &HashMap<String, String>,
    state_files: &[Vec<ImportAttachment>],
    snapshot_now: bool,
) -> Result<ItemOutcome> {
    let id = item
        .assigned_id
        .clone()
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = clock::now();
    let created = item.created_at.clone().unwrap_or_else(|| now.clone());
    let updated = item.updated_at.clone().unwrap_or_else(|| created.clone());
    let mut new_binaries = Vec::new();
    let mut problems = Vec::new();
    let icon = icon_text(tx, item.icon.as_ref(), &mut new_binaries)?;
    let (secret, digits, period, algorithm) = otp_columns(item);
    let aliases = item.autofill_aliases.as_ref().map(|v| v.to_string());
    tx.execute(
        "INSERT INTO haex_passwords_item_details \
         (id, title, username, password, note, icon, color, url, otp_secret, otp_digits, \
          otp_period, otp_algorithm, expires_at, autofill_aliases, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            id,
            item.title,
            item.username,
            item.password,
            item.note,
            icon,
            item.color,
            item.url,
            secret,
            digits,
            period,
            algorithm,
            item.expires_at,
            aliases,
            created,
            updated,
        ],
    )?;
    tags::set_item_tags(tx, &id, &item.tags)?;
    for field in &item.key_values {
        if field.key.trim().is_empty() {
            continue;
        }
        tx.execute(
            "INSERT INTO haex_passwords_item_key_values (id, item_id, key, value, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                Uuid::new_v4().to_string(),
                id,
                field.key,
                field.value,
                updated
            ],
        )?;
    }
    link_group(tx, item, &id, group_ids)?;
    let mut written_passkeys = 0;
    for passkey in &item.passkeys {
        let mut input = passkey.clone();
        input.item_id = Some(id.clone());
        if passkeys::insert(tx, &input)? == InsertOutcome::Duplicate {
            problems.push(Problem::field(
                AttentionKind::PasskeyDuplicate,
                &format!("passkey {}", passkey.relying_party_id),
            ));
        } else {
            written_passkeys += 1;
        }
    }
    let mut state_ids = Vec::new();
    for (index, state) in item.history.iter().enumerate() {
        let files = state_files.get(index).map(Vec::as_slice).unwrap_or(&[]);
        state_ids.push(write_state(tx, &id, state, files, &now)?);
    }
    if snapshot_now {
        crate::passwords::snapshots::take_snapshot(tx, &id)?;
    }
    Ok(ItemOutcome {
        id,
        passkeys: written_passkeys,
        state_ids,
        new_binaries,
        problems,
    })
}

pub(super) fn link_group(
    tx: &mut CrdtTransaction<'_>,
    item: &ImportItem,
    item_id: &str,
    group_ids: &HashMap<String, String>,
) -> Result<()> {
    let mapped = item
        .group_ref
        .as_ref()
        .and_then(|r| group_ids.get(r))
        .cloned();
    let (group, from) = if item.trashed && mapped.as_deref().is_none_or(|g| g == TRASH_GROUP_ID) {
        let from = item
            .trashed_from_ref
            .as_ref()
            .and_then(|r| group_ids.get(r))
            .cloned();
        (Some(TRASH_GROUP_ID.to_string()), from)
    } else {
        (mapped, None)
    };
    if let Some(group) = group {
        tx.execute(
            concat!(
                "INSERT INTO haex_passwords_group_items \
                 (id, item_id, group_id, trashed_from_group_id) VALUES (",
                row_id_sql!("haex_passwords_group_items", "?1"),
                ", ?1, ?2, ?3)"
            ),
            params![item_id, group, from],
        )?;
    }
    Ok(())
}

/// An earlier state with the time of the source. Its document names the attachments by hash; the
/// binaries and the link rows follow later, each attachment in a write of its own.
pub(super) fn write_state(
    tx: &mut CrdtTransaction<'_>,
    item_id: &str,
    state: &ImportState,
    files: &[ImportAttachment],
    now: &str,
) -> Result<String> {
    let id = Uuid::new_v4().to_string();
    let mut data: SnapshotData = state.data.clone();
    data.attachments = files
        .iter()
        .map(|f| SnapshotAttachment {
            file_name: binaries::sanitize_file_name(&f.file_name),
            binary_hash: binaries::hash_bytes(&f.bytes),
        })
        .collect();
    let text = serde_json::to_string(&data).map_err(|_| HaexError::CrdtInit {
        reason: "a history state could not be written".to_string(),
    })?;
    let modified = state.modified_at.clone().unwrap_or_else(|| now.to_string());
    tx.execute(
        "INSERT INTO haex_passwords_item_snapshots \
         (id, item_id, snapshot_data, created_at, modified_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![id, item_id, text, modified],
    )?;
    Ok(id)
}

/// One attachment in its own write; returns the hash if its binary row was new.
pub(super) fn write_attachment(tx: &mut CrdtTransaction<'_>, job: &Job) -> Result<Option<String>> {
    let hash = binaries::hash_bytes(&job.bytes);
    let inserted = binaries::ensure_binary(tx, &hash, &job.bytes, "attachment")?;
    match &job.snapshot_id {
        Some(snapshot_id) => {
            tx.execute(
                "INSERT INTO haex_passwords_snapshot_binaries \
                 (id, snapshot_id, binary_hash, file_name) VALUES (?1, ?2, ?3, ?4)",
                params![
                    Uuid::new_v4().to_string(),
                    snapshot_id,
                    hash,
                    binaries::sanitize_file_name(&job.file_name)
                ],
            )?;
        }
        None => {
            binaries::link_attachment(
                tx,
                &job.item_id,
                &job.file_name,
                &hash,
                job.bytes.len() as u64,
            )?;
            if job.last_current {
                crate::passwords::snapshots::take_snapshot(tx, &job.item_id)?;
            }
        }
    }
    Ok(inserted.then_some(hash))
}
