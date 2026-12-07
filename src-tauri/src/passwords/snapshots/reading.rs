//! Reads the history of an entry: the list of states, one state without its secrets, and a secret of a state on the user's request.

use super::super::model::{
    HistorySecret, RevealedSecret, SnapshotAttachmentView, SnapshotHeader, SnapshotKeyValueView,
    SnapshotView,
};
use super::super::snapshots_pass::{self};
use super::{changed_fields, parse, SnapshotData, CURRENT_VERSION};
use crate::error::{HaexError, Result};
use crate::storage::query::Query;
use haex_crdt::rusqlite::params;
use zeroize::Zeroizing;

pub(super) struct Row {
    pub(super) id: String,
    pub(super) item_id: String,
    pub(super) modified_at: Option<String>,
    pub(super) data: SnapshotData,
}

pub(super) fn load_rows(q: &mut impl Query, sql: &str, arg: &str) -> Result<Vec<Row>> {
    let raw: Vec<(String, String, Option<String>, String)> =
        q.query_map(sql, params![arg], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
    raw.into_iter()
        .map(|(id, item_id, modified_at, text)| {
            Ok(Row {
                id,
                item_id,
                modified_at,
                data: parse(&text)?,
            })
        })
        .collect()
}

/// The states of an entry, newest first, each with the names of what changed against the state
/// before it.
pub fn list(q: &mut impl Query, item_id: &str) -> Result<Vec<SnapshotHeader>> {
    let rows = load_rows(
        q,
        "SELECT id, item_id, modified_at, snapshot_data FROM haex_passwords_item_snapshots \
         WHERE item_id = ?1 ORDER BY modified_at DESC, created_at DESC, rowid DESC",
        item_id,
    )?;
    Ok(rows
        .iter()
        .enumerate()
        .map(|(i, row)| SnapshotHeader {
            id: row.id.clone(),
            item_id: row.item_id.clone(),
            modified_at: row.modified_at.clone(),
            changed_fields: changed_fields(rows.get(i + 1).map(|older| &older.data), &row.data),
            attachment_count: u32::try_from(row.data.attachments.len()).unwrap_or(u32::MAX),
        })
        .collect())
}

/// One state to show, reveal from or restore. A state of a newer format than this build knows is
/// refused: reading it would drop what the newer build stored, and a restore would write that loss
/// back. The list still shows it, since it names changes only.
pub(super) fn one_row(q: &mut impl Query, snapshot_id: &str) -> Result<Row> {
    let row = load_rows(
        q,
        "SELECT id, item_id, modified_at, snapshot_data FROM haex_passwords_item_snapshots \
         WHERE id = ?1",
        snapshot_id,
    )?
    .into_iter()
    .next()
    .ok_or(HaexError::PasswordsNotFound)?;
    if row.data.version > CURRENT_VERSION {
        return Err(HaexError::CrdtInit {
            reason: "a history state is not readable".to_string(),
        });
    }
    Ok(row)
}

/// One state without its secrets.
pub fn get(q: &mut impl Query, snapshot_id: &str) -> Result<SnapshotView> {
    let row = one_row(q, snapshot_id)?;
    let data = row.data;
    let mut attachments = Vec::new();
    for attachment in &data.attachments {
        let available = q
            .query_row(
                "SELECT COUNT(*) FROM haex_passwords_binaries WHERE hash = ?1",
                params![attachment.binary_hash],
                |r| r.get::<_, i64>(0),
            )?
            .unwrap_or(0)
            > 0;
        attachments.push(SnapshotAttachmentView {
            file_name: attachment.file_name.clone(),
            binary_hash: attachment.binary_hash.clone(),
            available,
        });
    }
    Ok(SnapshotView {
        id: row.id,
        item_id: row.item_id,
        modified_at: row.modified_at,
        has_password: data.password.as_deref().is_some_and(|p| !p.is_empty()),
        has_otp_secret: data
            .otp_secret
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty()),
        title: data.title,
        username: data.username,
        url: data.url,
        note: data.note,
        icon: data.icon,
        color: data.color,
        expires_at: data.expires_at,
        otp_digits: data.otp_digits,
        otp_period: data.otp_period,
        otp_algorithm: data.otp_algorithm,
        tags: data.tag_names,
        key_values: data
            .key_values
            .iter()
            .map(|field| SnapshotKeyValueView {
                key: field.key.clone(),
                has_value: field.value.as_deref().is_some_and(|v| !v.is_empty()),
            })
            .collect(),
        attachments,
        pass: data.pass.as_ref().map(snapshots_pass::view),
    })
}

/// A secret of a state, on the user's explicit request.
pub fn reveal(
    q: &mut impl Query,
    snapshot_id: &str,
    field: &HistorySecret,
) -> Result<RevealedSecret> {
    let data = one_row(q, snapshot_id)?.data;
    let value = match field {
        HistorySecret::Password => data.password,
        HistorySecret::OtpSecret => data.otp_secret,
        HistorySecret::KeyValue { key } => {
            data.key_values
                .into_iter()
                .find(|kv| kv.key.as_deref() == Some(key.as_str()))
                .ok_or(HaexError::PasswordsNotFound)?
                .value
        }
        HistorySecret::Code { index } => data
            .pass
            .and_then(|pass| pass.codes.into_iter().nth(*index as usize))
            .map(|code| code.value)
            .ok_or(HaexError::PasswordsNotFound)?
            .into(),
    };
    Ok(RevealedSecret {
        value: Zeroizing::new(value.unwrap_or_default()),
    })
}
