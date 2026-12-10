//! Creates an entry, of any type, with its tags, custom fields and folder in one write.

use super::super::kind::EntryType;
use super::super::model::ItemInput;
use super::super::totp::{self};
use super::super::{clock, snapshots, tags};
use super::invalid;
use crate::error::Result;
use crate::sync::row_ids::row_id_sql;
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

/// Creates an entry with its tags, custom fields and folder in the caller's transaction. A secret
/// that is not valid is refused (FR-003); a missing title is fine (FR-001).
pub fn create_item(
    tx: &mut CrdtTransaction<'_>,
    input: &ItemInput,
    group_id: Option<&str>,
) -> Result<String> {
    create_item_as(tx, input, group_id, &EntryType::Login, |_, _| Ok(()))
}

/// [`create_item`] for an entry of any type: the row is written with `kind`, and `details` writes
/// what belongs to the type (a pass writes its detail row and codes) before the first state is
/// taken, so the state already holds it (spec 092, FR-032).
pub fn create_item_as(
    tx: &mut CrdtTransaction<'_>,
    input: &ItemInput,
    group_id: Option<&str>,
    kind: &EntryType,
    details: impl FnOnce(&mut CrdtTransaction<'_>, &str) -> Result<()>,
) -> Result<String> {
    let otp = match input.otp_secret.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(text) => Some(totp::resolve(
            text,
            input.otp_digits.map(i64::from),
            input.otp_period.map(i64::from),
            input.otp_algorithm.as_deref(),
        )?),
        None => None,
    };
    if let Some(group) = group_id {
        let exists = tx
            .query_row(
                "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = ?1",
                params![group],
                |r| r.get::<_, i64>(0),
            )?
            .unwrap_or(0);
        if exists == 0 {
            return Err(invalid("group"));
        }
        // A folder in the trash takes nothing in: restoring it would carry the entry along, and a
        // Wallet folder is not Wallet's while it lies there, so the place check could not see it.
        if super::super::groups::is_in_trash(tx, group)? {
            return Err(invalid("target_in_trash"));
        }
    }
    super::super::groups::check_place(tx, kind, group_id)?;
    let id = Uuid::new_v4().to_string();
    let now = clock::now();
    let (secret, digits, period, algorithm) = match &otp {
        Some(p) => (
            Some(p.normalised_secret().to_string()),
            i64::from(p.digits),
            i64::from(p.period),
            p.algorithm.as_str(),
        ),
        None => (None, 6, 30, "SHA1"),
    };
    tx.execute(
        "INSERT INTO haex_passwords_item_details \
         (id, title, username, password, note, icon, color, url, otp_secret, otp_digits, \
          otp_period, otp_algorithm, expires_at, autofill_aliases, created_at, updated_at, kind) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15, ?16)",
        params![
            id,
            input.title,
            input.username,
            input.password,
            input.note,
            input.icon,
            input.color,
            input.url,
            secret,
            digits,
            period,
            algorithm,
            input.expires_at,
            input.autofill_aliases,
            now,
            kind.as_text(),
        ],
    )?;
    tags::set_item_tags(tx, &id, &input.tags)?;
    for field in &input.key_values {
        if field.key.trim().is_empty() {
            continue;
        }
        tx.execute(
            "INSERT INTO haex_passwords_item_key_values (id, item_id, key, value, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![Uuid::new_v4().to_string(), id, field.key, field.value, now],
        )?;
    }
    if let Some(group) = group_id {
        tx.execute(
            concat!(
                "INSERT INTO haex_passwords_group_items (id, item_id, group_id) VALUES (",
                row_id_sql!("haex_passwords_group_items", "?1"),
                ", ?1, ?2)"
            ),
            params![id, group],
        )?;
    }
    details(tx, &id)?;
    snapshots::take_snapshot(tx, &id)?;
    Ok(id)
}
