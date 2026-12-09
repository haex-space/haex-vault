//! Applies a partial update to an entry: the conflict check against its last change, the OTP part and the custom fields.

use super::super::model::{ItemPatch, KeyValuePatch, Patch};
use super::super::sets::Sets;
use super::super::totp::{self};
use super::super::{clock, snapshots, tags};
use super::conflict;
use crate::error::Result;
use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use uuid::Uuid;

/// The columns of an entry as an update compares them.
pub(super) struct Stored {
    pub(super) title: Option<String>,
    pub(super) username: Option<String>,
    pub(super) password: Option<String>,
    pub(super) note: Option<String>,
    pub(super) url: Option<String>,
    pub(super) icon: Option<String>,
    pub(super) color: Option<String>,
    pub(super) expires_at: Option<String>,
    pub(super) autofill_aliases: Option<String>,
    pub(super) secret: Option<String>,
    pub(super) digits: Option<i64>,
    pub(super) period: Option<i64>,
    pub(super) algorithm: Option<String>,
    pub(super) updated_at: Option<String>,
}

/// Applies a partial update to an entry if `expected_updated_at` is still its token, and returns
/// the new token. A missing entry is `PasswordsConflict { deleted }`, a changed one `{ changed }`.
/// The TOTP is validated only when the patch touches it, so an entry with an invalid stored secret
/// stays editable (FR-003).
pub fn update_item(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    expected_updated_at: &str,
    patch: &ItemPatch,
) -> Result<String> {
    update_item_with(tx, id, expected_updated_at, patch, |_, _| Ok(()))
}

/// [`update_item`] for an entry whose type has more to write: `details` runs after the shared
/// columns and before the state is taken (spec 092, a pass writes its detail row and codes).
pub fn update_item_with(
    tx: &mut CrdtTransaction<'_>,
    id: &str,
    expected_updated_at: &str,
    patch: &ItemPatch,
    details: impl FnOnce(&mut CrdtTransaction<'_>, &str) -> Result<()>,
) -> Result<String> {
    let stored = tx
        .query_row(
            "SELECT title, username, password, note, url, icon, color, expires_at, \
                    autofill_aliases, otp_secret, otp_digits, otp_period, otp_algorithm, \
                    updated_at FROM haex_passwords_item_details WHERE id = ?1",
            params![id],
            |r| {
                Ok(Stored {
                    title: r.get(0)?,
                    username: r.get(1)?,
                    password: r.get(2)?,
                    note: r.get(3)?,
                    url: r.get(4)?,
                    icon: r.get(5)?,
                    color: r.get(6)?,
                    expires_at: r.get(7)?,
                    autofill_aliases: r.get(8)?,
                    secret: r.get(9)?,
                    digits: r.get(10)?,
                    period: r.get(11)?,
                    algorithm: r.get(12)?,
                    updated_at: r.get(13)?,
                })
            },
        )?
        .ok_or_else(|| conflict("deleted"))?;
    if stored.updated_at.as_deref() != Some(expected_updated_at) {
        return Err(conflict("changed"));
    }

    let mut sets = Sets::default();
    sets.text("title", &stored.title, &patch.title);
    sets.text("username", &stored.username, &patch.username);
    sets.text("password", &stored.password, &patch.password);
    sets.text("note", &stored.note, &patch.note);
    sets.text("url", &stored.url, &patch.url);
    sets.text("icon", &stored.icon, &patch.icon);
    sets.text("color", &stored.color, &patch.color);
    sets.text("expires_at", &stored.expires_at, &patch.expires_at);
    sets.text(
        "autofill_aliases",
        &stored.autofill_aliases,
        &patch.autofill_aliases,
    );
    apply_otp(&mut sets, &stored, patch)?;

    // ponytail: the token is the update time in milliseconds, made strictly increasing per entry
    // (ceiling: two devices writing within one millisecond are told apart by sync, not by this
    // check; upgrade path: compare the row HLC).
    let new_token = clock::now_after(stored.updated_at.as_deref());
    sets.push("updated_at", new_token.clone());
    sets.execute(tx, "haex_passwords_item_details", "id", id)?;

    if let Some(names) = &patch.tags {
        tags::set_item_tags(tx, id, names)?;
    }
    if let Some(fields) = &patch.key_values {
        replace_key_values(tx, id, fields, &new_token)?;
    }
    details(tx, id)?;
    snapshots::take_snapshot(tx, id)?;
    Ok(new_token)
}

/// The OTP part of an update: validated and written only when the patch touches a TOTP field.
pub(super) fn apply_otp(sets: &mut Sets, stored: &Stored, patch: &ItemPatch) -> Result<()> {
    let touched = !matches!(
        (
            &patch.otp_secret,
            &patch.otp_digits,
            &patch.otp_period,
            &patch.otp_algorithm
        ),
        (Patch::Keep, Patch::Keep, Patch::Keep, Patch::Keep)
    );
    if !touched {
        return Ok(());
    }
    let number = |patch: &Patch<u32>, current: Option<i64>, fresh_secret: bool| match patch {
        Patch::Set(v) => Some(i64::from(*v)),
        Patch::Clear => None,
        Patch::Keep => {
            if fresh_secret {
                None
            } else {
                current
            }
        }
    };
    let fresh_secret = matches!(patch.otp_secret, Patch::Set(_));
    let digits = number(&patch.otp_digits, stored.digits, fresh_secret);
    let period = number(&patch.otp_period, stored.period, fresh_secret);
    let algorithm = match &patch.otp_algorithm {
        Patch::Set(v) => Some(v.clone()),
        Patch::Clear => None,
        Patch::Keep if fresh_secret => None,
        Patch::Keep => stored.algorithm.clone(),
    };
    let secret_text = match &patch.otp_secret {
        Patch::Set(text) => Some(text.clone()),
        Patch::Clear => None,
        Patch::Keep => stored.secret.clone(),
    };
    let Some(text) = secret_text.filter(|t| !t.trim().is_empty()) else {
        // No secret: the parts are only checked for their ranges.
        let (d, p, a) = totp::validate_parts(digits, period, algorithm.as_deref())?;
        if stored.secret.is_some() {
            sets.push("otp_secret", Option::<String>::None);
        }
        write_parts(sets, stored, d, p, a.as_str());
        return Ok(());
    };
    let params = totp::resolve(&text, digits, period, algorithm.as_deref())?;
    let normalised = params.normalised_secret().to_string();
    if stored.secret.as_deref() != Some(normalised.as_str()) {
        sets.push("otp_secret", normalised);
    }
    write_parts(
        sets,
        stored,
        params.digits,
        params.period,
        params.algorithm.as_str(),
    );
    Ok(())
}

pub(super) fn write_parts(
    sets: &mut Sets,
    stored: &Stored,
    digits: u32,
    period: u32,
    algorithm: &str,
) {
    if stored.digits != Some(i64::from(digits)) {
        sets.push("otp_digits", i64::from(digits));
    }
    if stored.period != Some(i64::from(period)) {
        sets.push("otp_period", i64::from(period));
    }
    if stored.algorithm.as_deref() != Some(algorithm) {
        sets.push("otp_algorithm", algorithm.to_string());
    }
}

/// Makes the custom fields of an entry the given list: rows with an empty key are dropped, a field
/// with an `id` keeps its row (a missing `value` keeps the stored one), others are created, stored
/// fields that are not listed are deleted.
pub(super) fn replace_key_values(
    tx: &mut CrdtTransaction<'_>,
    item_id: &str,
    fields: &[KeyValuePatch],
    now: &str,
) -> Result<()> {
    let existing: Vec<(String, Option<String>, Option<String>)> = tx.query_map(
        "SELECT id, key, value FROM haex_passwords_item_key_values WHERE item_id = ?1",
        params![item_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut kept = Vec::new();
    for field in fields.iter().filter(|f| !f.key.trim().is_empty()) {
        let stored = field
            .id
            .as_deref()
            .and_then(|id| existing.iter().find(|(stored_id, _, _)| stored_id == id));
        match stored {
            Some((stored_id, stored_key, stored_value)) => {
                kept.push(stored_id.clone());
                let mut sets = Sets::default();
                if stored_key.as_deref() != Some(field.key.as_str()) {
                    sets.push("key", field.key.clone());
                }
                if let Some(value) = &field.value {
                    if stored_value.as_deref() != Some(value.as_str()) {
                        sets.push("value", value.clone());
                    }
                }
                if sets.is_empty() {
                    continue;
                }
                sets.push("updated_at", now.to_string());
                sets.execute(tx, "haex_passwords_item_key_values", "id", stored_id)?;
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
    for (id, _, _) in existing.iter().filter(|(id, _, _)| !kept.contains(id)) {
        tx.execute(
            "DELETE FROM haex_passwords_item_key_values WHERE id = ?1",
            params![id],
        )?;
    }
    Ok(())
}
