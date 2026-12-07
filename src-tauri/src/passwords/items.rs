//! Entries (spec 034, US1): the overview without secrets, the detail with flags, creating and the
//! partial update with the conflict check (research R7 and R15). Reads take any [`Query`], writes
//! a [`CrdtTransaction`].
//!
//! An update writes only the columns that really change: haex-crdt merges per column, so two
//! devices that change different fields of one entry both keep their change (FR-037). Writes use
//! check-then-write instead of `ON CONFLICT DO UPDATE` (see `storage/preferences.rs`).

use std::collections::HashMap;

use haex_crdt::rusqlite::{params, ToSql};

use super::kind::EntryType;
use super::model::{
    AttachmentView, GroupRow, ItemDetail, ItemHeader, KeyValueView, Overview, TagRef, TagRow,
};
use super::passkeys;
use super::totp::{self, otp_state, OtpParams};
use crate::error::{HaexError, Result};
use crate::storage::query::Query;

mod create;
mod update;
mod visibility;

pub use create::{create_item, create_item_as};
pub use update::{update_item, update_item_with};
pub use visibility::{
    agent_headers, headers_in_scope, headers_in_scope_of, item_state, trashed_item_ids, StoredState,
};

fn conflict(reason: &str) -> HaexError {
    HaexError::PasswordsConflict {
        reason: reason.to_string(),
    }
}

fn invalid(reason: &str) -> HaexError {
    HaexError::InvalidInput {
        reason: reason.to_string(),
    }
}

type HeaderRow = (String, ItemHeader);

/// The headers (all, or the one of `only`) with tags and counts attached. Never selects a note, a
/// secret or a binary.
pub(super) fn load_headers(q: &mut impl Query, only: Option<&str>) -> Result<Vec<ItemHeader>> {
    let filter = if only.is_some() {
        "WHERE d.id = ?1"
    } else {
        ""
    };
    let sql = format!(
        "SELECT d.id, d.title, d.username, d.url, d.icon, d.color, d.expires_at, \
                d.created_at, d.updated_at, \
                CASE WHEN d.password IS NOT NULL AND d.password <> '' THEN 1 ELSE 0 END, \
                CASE WHEN d.otp_secret IS NOT NULL AND trim(d.otp_secret) <> '' THEN 1 ELSE 0 END, \
                CASE WHEN g.id IS NULL THEN NULL ELSE gi.group_id END, \
                gi.trashed_from_group_id, d.owner, d.kind, \
                pd.pass_kind, pd.start_date, pd.start_at, pd.start_zone, pd.parent_id, \
                CASE WHEN pd.source_id IS NOT NULL THEN 1 ELSE 0 END \
         FROM haex_passwords_item_details d \
         LEFT JOIN haex_passwords_pass_details pd ON pd.item_id = d.id \
         LEFT JOIN haex_passwords_group_items gi ON gi.item_id = d.id \
         LEFT JOIN haex_passwords_groups g ON g.id = gi.group_id \
         {filter} ORDER BY d.created_at, d.id"
    );
    let owned = only.map(str::to_owned);
    let bound: Vec<&dyn ToSql> = owned.iter().map(|id| id as &dyn ToSql).collect();
    let rows: Vec<HeaderRow> = q.query_map(&sql, &bound, |r| {
        let id: String = r.get(0)?;
        Ok((
            id.clone(),
            ItemHeader {
                id,
                title: r.get(1)?,
                username: r.get(2)?,
                url: r.get(3)?,
                icon: r.get(4)?,
                color: r.get(5)?,
                expires_at: r.get(6)?,
                created_at: r.get(7)?,
                updated_at: r.get(8)?,
                has_password: r.get::<_, i64>(9)? != 0,
                has_totp: r.get::<_, i64>(10)? != 0,
                group_id: r.get(11)?,
                trashed_from_group_id: r.get(12)?,
                owner: r.get(13)?,
                kind: EntryType::parse(&r.get::<_, String>(14)?),
                pass_kind: r.get(15)?,
                start_date: r.get(16)?,
                start_at: r.get(17)?,
                start_zone: r.get(18)?,
                parent_id: r.get(19)?,
                imported_from_file: r.get::<_, i64>(20)? != 0,
                tags: Vec::new(),
                passkey_count: 0,
                attachment_count: 0,
            },
        ))
    })?;
    let mut headers: Vec<ItemHeader> = rows.into_iter().map(|(_, h)| h).collect();
    // A pass whose detail row is missing (it has not arrived by sync yet) reads as `other`
    // (spec 092, data-model.md); the next write of the pass repairs the row.
    for header in headers
        .iter_mut()
        .filter(|h| h.kind.is_pass() && h.pass_kind.is_none())
    {
        header.pass_kind = Some("other".to_owned());
    }
    attach_tags_and_counts(q, &mut headers, only)?;
    Ok(headers)
}

fn attach_tags_and_counts(
    q: &mut impl Query,
    headers: &mut [ItemHeader],
    only: Option<&str>,
) -> Result<()> {
    let owned = only.map(str::to_owned);
    let bound: Vec<&dyn ToSql> = owned.iter().map(|id| id as &dyn ToSql).collect();
    let (tag_filter, item_filter) = if only.is_some() {
        ("WHERE it.item_id = ?1", "AND item_id = ?1")
    } else {
        ("", "")
    };
    let tag_rows: Vec<(String, TagRef)> = q.query_map(
        &format!(
            "SELECT it.item_id, t.id, t.name, t.color FROM haex_passwords_item_tags it \
             JOIN haex_passwords_tags t ON t.id = it.tag_id {tag_filter} \
             ORDER BY t.name COLLATE NOCASE, t.id"
        ),
        &bound,
        |r| {
            Ok((
                r.get(0)?,
                TagRef {
                    id: r.get(1)?,
                    name: r.get(2)?,
                    color: r.get(3)?,
                },
            ))
        },
    )?;
    let mut by_item: HashMap<String, Vec<TagRef>> = HashMap::new();
    for (item, tag) in tag_rows {
        by_item.entry(item).or_default().push(tag);
    }
    let passkeys: HashMap<String, u32> = q
        .query_map(
            &format!(
                "SELECT item_id, COUNT(*) FROM haex_passwords_passkeys \
                 WHERE item_id IS NOT NULL {item_filter} GROUP BY item_id"
            ),
            &bound,
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)),
        )?
        .into_iter()
        .collect();
    let attachments: HashMap<String, u32> = q
        .query_map(
            &format!(
                "SELECT item_id, COUNT(*) FROM haex_passwords_item_binaries \
                 WHERE 1 = 1 {item_filter} GROUP BY item_id"
            ),
            &bound,
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)),
        )?
        .into_iter()
        .collect();
    for header in headers {
        header.tags = by_item.remove(&header.id).unwrap_or_default();
        header.passkey_count = passkeys.get(&header.id).copied().unwrap_or(0);
        header.attachment_count = attachments.get(&header.id).copied().unwrap_or(0);
    }
    Ok(())
}

/// Every entry (the trash included), every folder and every tag with its count: the user's
/// overview. No secret, note or binary is selected.
pub fn load_overview(q: &mut impl Query) -> Result<Overview> {
    let headers = load_headers(q, None)?;
    let groups = q.query_map(
        "SELECT id, name, description, icon, color, sort_order, parent_id, trashed_from_parent_id \
         FROM haex_passwords_groups ORDER BY COALESCE(sort_order, 0), name COLLATE NOCASE, id",
        &[],
        |r| {
            Ok(GroupRow {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                icon: r.get(3)?,
                color: r.get(4)?,
                sort_order: r.get(5)?,
                parent_id: r.get(6)?,
                trashed_from_parent_id: r.get(7)?,
            })
        },
    )?;
    let tags = q.query_map(
        "SELECT t.id, t.name, t.color, COUNT(it.id) FROM haex_passwords_tags t \
         LEFT JOIN haex_passwords_item_tags it ON it.tag_id = t.id \
         GROUP BY t.id, t.name, t.color ORDER BY t.name COLLATE NOCASE, t.id",
        &[],
        |r| {
            Ok(TagRow {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                item_count: r.get(3)?,
            })
        },
    )?;
    Ok(Overview {
        headers,
        groups,
        tags,
    })
}

struct OtpColumns {
    note: Option<String>,
    autofill_aliases: Option<String>,
    secret: Option<String>,
    digits: Option<i64>,
    period: Option<i64>,
    algorithm: Option<String>,
}

/// The entry with flags instead of secrets (the custom values excepted, see `KeyValueView`), or
/// `None` when it does not exist.
pub fn get_item(q: &mut impl Query, id: &str) -> Result<Option<ItemDetail>> {
    let Some(header) = load_headers(q, Some(id))?.into_iter().next() else {
        return Ok(None);
    };
    let Some(cols) = q.query_row(
        "SELECT note, autofill_aliases, otp_secret, otp_digits, otp_period, otp_algorithm \
         FROM haex_passwords_item_details WHERE id = ?1",
        params![id],
        |r| {
            Ok(OtpColumns {
                note: r.get(0)?,
                autofill_aliases: r.get(1)?,
                secret: r.get(2)?,
                digits: r.get(3)?,
                period: r.get(4)?,
                algorithm: r.get(5)?,
            })
        },
    )?
    else {
        return Ok(None);
    };
    let key_values = q.query_map(
        "SELECT id, key, value, CASE WHEN value IS NOT NULL AND value <> '' THEN 1 ELSE 0 END \
         FROM haex_passwords_item_key_values WHERE item_id = ?1 ORDER BY rowid",
        params![id],
        |r| {
            Ok(KeyValueView {
                id: r.get(0)?,
                key: r.get(1)?,
                value: r.get(2)?,
                has_value: r.get::<_, i64>(3)? != 0,
            })
        },
    )?;
    let attachments = q.query_map(
        "SELECT ib.id, ib.file_name, b.size, ib.binary_hash \
         FROM haex_passwords_item_binaries ib \
         JOIN haex_passwords_binaries b ON b.hash = ib.binary_hash \
         WHERE ib.item_id = ?1 ORDER BY ib.rowid",
        params![id],
        |r| {
            Ok(AttachmentView {
                id: r.get(0)?,
                file_name: r.get(1)?,
                size: r.get::<_, i64>(2)?.max(0) as u64,
                binary_hash: r.get(3)?,
            })
        },
    )?;
    let has_secret = cols.secret.as_deref().is_some_and(|s| !s.trim().is_empty());
    let otp_state = otp_state(
        cols.secret.as_deref(),
        cols.digits,
        cols.period,
        cols.algorithm.as_deref(),
    );
    Ok(Some(ItemDetail {
        header,
        note: cols.note,
        autofill_aliases: cols.autofill_aliases,
        otp_digits: cols.digits.and_then(|d| u32::try_from(d).ok()),
        otp_period: cols.period.and_then(|p| u32::try_from(p).ok()),
        otp_algorithm: cols.algorithm,
        has_otp_secret: has_secret,
        otp_state,
        key_values,
        attachments,
        passkeys: passkeys::list_for_item(q, id)?,
        references: Default::default(),
    }))
}

/// The parameters of the stored TOTP of an entry: `PasswordsNotFound` for a missing entry,
/// `InvalidInput` for a missing or invalid secret, digits, period or algorithm.
pub fn otp_params_of(q: &mut impl Query, id: &str) -> Result<OtpParams> {
    let cols = q
        .query_row(
            "SELECT otp_secret, otp_digits, otp_period, otp_algorithm \
             FROM haex_passwords_item_details WHERE id = ?1",
            params![id],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )?
        .ok_or(HaexError::PasswordsNotFound)?;
    let secret = cols.0.unwrap_or_default();
    totp::stored_params(&secret, cols.1, cols.2, cols.3.as_deref())
}
