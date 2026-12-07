//! The history of an entry (spec 034, US4, FR-017, FR-018, research R5). After every change the
//! **new** state is saved as a self-contained JSON document (`SnapshotData`, `version: 2`, older ones read as 1) together
//! with the links to its attachments (spec 092: a pass adds its own block, `snapshots_pass.rs`); the state before stays as the earlier row. Nothing is written
//! when nothing changed. Restoring a state makes it the current one and adds a state of its own, so
//! no state is ever lost. A state does not hold the folder or the passkeys.
//!
//! Reading tolerates states written by haex-vault 2.x (Legacy), which know neither `version` nor the TOTP
//! parameters nor `autofillAliases`.

use std::fmt;

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::snapshots_pass::{self, SnapshotPass};
use super::{clock, tags};
use crate::error::{HaexError, Result};
use crate::storage::query::Query;

mod reading;
mod restore;

use reading::one_row;
pub use reading::{get, list, reveal};
pub use restore::restore;

/// Version 2 (spec 092) adds the optional pass block. A state of an older build has no `version`
/// and is version 1, so a stored state without one reads as 1, never as the current version.
const CURRENT_VERSION: u32 = 2;

fn stored_without_version() -> u32 {
    1
}

/// A custom field of a state, with its value.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotKeyValue {
    pub key: Option<String>,
    pub value: Option<String>,
}

/// An attachment of a state: the name under which it was linked and the hash of its binary data.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotAttachment {
    pub file_name: String,
    pub binary_hash: String,
}

/// The JSON of a state (`item_snapshots.snapshot_data`). Missing fields read as empty. It holds
/// secrets, so `Debug` prints none of them.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SnapshotData {
    #[serde(default = "stored_without_version")]
    pub version: u32,
    pub title: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub url: Option<String>,
    pub note: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub expires_at: Option<String>,
    pub otp_secret: Option<String>,
    pub otp_digits: Option<u32>,
    pub otp_period: Option<u32>,
    pub otp_algorithm: Option<String>,
    pub autofill_aliases: Option<serde_json::Value>,
    pub tag_names: Vec<String>,
    pub key_values: Vec<SnapshotKeyValue>,
    pub attachments: Vec<SnapshotAttachment>,
    /// A pass: its kind, start and codes. `None` for a login and for every state of version 1.
    pub pass: Option<SnapshotPass>,
}

impl Default for SnapshotData {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            title: None,
            username: None,
            password: None,
            url: None,
            note: None,
            icon: None,
            color: None,
            expires_at: None,
            otp_secret: None,
            otp_digits: None,
            otp_period: None,
            otp_algorithm: None,
            autofill_aliases: None,
            tag_names: Vec::new(),
            key_values: Vec::new(),
            attachments: Vec::new(),
            pass: None,
        }
    }
}

impl fmt::Debug for SnapshotData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SnapshotData")
            .field("version", &self.version)
            .field("title", &self.title)
            .field("secrets", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// The state of an entry as it is now; `None` for an entry that does not exist.
fn build_current(
    q: &mut impl Query,
    item_id: &str,
) -> Result<Option<(SnapshotData, Option<String>)>> {
    type Row = (SnapshotData, Option<String>, Option<String>);
    let Some((mut data, aliases, updated_at)) = q.query_row(
        "SELECT title, username, password, url, note, icon, color, expires_at, otp_secret, \
                otp_digits, otp_period, otp_algorithm, autofill_aliases, updated_at \
         FROM haex_passwords_item_details WHERE id = ?1",
        params![item_id],
        |r| -> haex_crdt::rusqlite::Result<Row> {
            Ok((
                SnapshotData {
                    title: r.get(0)?,
                    username: r.get(1)?,
                    password: r.get(2)?,
                    url: r.get(3)?,
                    note: r.get(4)?,
                    icon: r.get(5)?,
                    color: r.get(6)?,
                    expires_at: r.get(7)?,
                    otp_secret: r.get(8)?,
                    otp_digits: r
                        .get::<_, Option<i64>>(9)?
                        .and_then(|v| u32::try_from(v).ok()),
                    otp_period: r
                        .get::<_, Option<i64>>(10)?
                        .and_then(|v| u32::try_from(v).ok()),
                    otp_algorithm: r.get(11)?,
                    ..SnapshotData::default()
                },
                r.get(12)?,
                r.get(13)?,
            ))
        },
    )?
    else {
        return Ok(None);
    };
    data.autofill_aliases =
        aliases.map(|text| serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)));
    let mut names = tags::names_of_item(q, item_id)?;
    names.sort();
    data.tag_names = names;
    data.key_values = q.query_map(
        "SELECT key, value FROM haex_passwords_item_key_values WHERE item_id = ?1 ORDER BY rowid",
        params![item_id],
        |r| {
            Ok(SnapshotKeyValue {
                key: r.get(0)?,
                value: r.get(1)?,
            })
        },
    )?;
    let mut attachments: Vec<SnapshotAttachment> = q.query_map(
        "SELECT file_name, binary_hash FROM haex_passwords_item_binaries WHERE item_id = ?1",
        params![item_id],
        |r| {
            Ok(SnapshotAttachment {
                file_name: r.get(0)?,
                binary_hash: r.get(1)?,
            })
        },
    )?;
    attachments.sort_by(|a, b| (&a.file_name, &a.binary_hash).cmp(&(&b.file_name, &b.binary_hash)));
    data.attachments = attachments;
    data.pass = snapshots_pass::build(q, item_id)?;
    Ok(Some((data, updated_at)))
}

fn parse(text: &str) -> Result<SnapshotData> {
    serde_json::from_str(text).map_err(|_| HaexError::CrdtInit {
        reason: "a history state is not readable".to_string(),
    })
}

/// Saves the entry's current state as a new history state unless it equals the newest one.
/// Returns whether a state was written.
pub fn take_snapshot(tx: &mut CrdtTransaction<'_>, item_id: &str) -> Result<bool> {
    let Some((current, updated_at)) = build_current(tx, item_id)? else {
        return Ok(false);
    };
    let newest: Option<String> = tx.query_row(
        "SELECT snapshot_data FROM haex_passwords_item_snapshots WHERE item_id = ?1 \
         ORDER BY modified_at DESC, created_at DESC, rowid DESC LIMIT 1",
        params![item_id],
        |r| r.get(0),
    )?;
    if let Some(text) = newest {
        // The version is the format of the document, not a change of the entry: a version-1 state
        // equals the same entry read now.
        if parse(&text).is_ok_and(|previous| {
            SnapshotData {
                version: current.version,
                ..previous
            } == current
        }) {
            return Ok(false);
        }
    }
    let id = Uuid::new_v4().to_string();
    let now = clock::now();
    let text = serde_json::to_string(&current).map_err(|_| HaexError::CrdtInit {
        reason: "a history state could not be written".to_string(),
    })?;
    tx.execute(
        "INSERT INTO haex_passwords_item_snapshots \
         (id, item_id, snapshot_data, created_at, modified_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            id,
            item_id,
            text,
            now,
            updated_at.unwrap_or_else(|| now.clone())
        ],
    )?;
    for attachment in &current.attachments {
        tx.execute(
            "INSERT INTO haex_passwords_snapshot_binaries (id, snapshot_id, binary_hash, file_name) \
             VALUES (?1, ?2, ?3, ?4)",
            params![
                Uuid::new_v4().to_string(),
                id,
                attachment.binary_hash,
                attachment.file_name
            ],
        )?;
    }
    Ok(true)
}

/// The names of the fields in which `next` differs from `previous` (all non-empty fields when there
/// is no previous state). The window maps the names to labels.
pub fn changed_fields(previous: Option<&SnapshotData>, next: &SnapshotData) -> Vec<String> {
    let empty = SnapshotData::default();
    let before = previous.unwrap_or(&empty);
    let mut names = Vec::new();
    let mut check = |name: &str, differs: bool| {
        if differs {
            names.push(name.to_string());
        }
    };
    check("title", before.title != next.title);
    check("username", before.username != next.username);
    check("password", before.password != next.password);
    check("url", before.url != next.url);
    check("note", before.note != next.note);
    check("icon", before.icon != next.icon);
    check("color", before.color != next.color);
    check("expiresAt", before.expires_at != next.expires_at);
    check("otpSecret", before.otp_secret != next.otp_secret);
    check("otpDigits", before.otp_digits != next.otp_digits);
    check("otpPeriod", before.otp_period != next.otp_period);
    check("otpAlgorithm", before.otp_algorithm != next.otp_algorithm);
    check(
        "autofillAliases",
        before.autofill_aliases != next.autofill_aliases,
    );
    check("tags", before.tag_names != next.tag_names);
    check("keyValues", before.key_values != next.key_values);
    check("attachments", before.attachments != next.attachments);
    names.extend(snapshots_pass::changed(
        before.pass.as_ref(),
        next.pass.as_ref(),
    ));
    names
}
