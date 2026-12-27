//! Copying entries and folders (spec 036, FR-015, FR-022, research R7, `passwords_copy`): a deep
//! copy in the caller's one transaction, so several hundred entries are all copied or none. A copy
//! is a new entry with a new id: every field by value (custom fields, tags, TOTP, aliases, expiry,
//! icon, colour), the attachments linked to the same binaries (nothing is stored twice), and on
//! request the history and the user name or password as a placeholder on the original. A passkey is
//! never copied; on request the copy shows it by a link (research R6). Folders are copied with
//! every subfolder and entry.

use haex_crdt::rusqlite::params;
use haex_crdt::CrdtTransaction;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use super::groups::is_in_trash;
use super::items::item_state;
use super::kind::EntryType;
use super::model::{Target, TargetKind};
use super::references::{build_token, RefKind};
use super::{clock, groups, passkey_links, snapshots, tags, TRASH_GROUP_ID};
use crate::error::{HaexError, Result};
use crate::storage::query::Query;

mod folders;

use crate::sync::row_ids::row_id_sql;
use folders::{copy_group, group_exists_outside_trash};

/// The title of a copy: the exact title for a single entry, or a suffix for several targets or a
/// folder (the window passes the localized default, " – Kopie" or " – Copy").
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub enum CopyTitle {
    Exact(String),
    Suffix(String),
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct CopyOptions {
    pub title: CopyTitle,
    #[serde(default)]
    pub history: bool,
    #[serde(default)]
    pub username_as_reference: bool,
    #[serde(default)]
    pub password_as_reference: bool,
    #[serde(default)]
    #[ts(optional)]
    pub passkeys_as_links: Option<bool>,
}

/// What a copy made. No ids: the window reloads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../src/types/bindings/")]
#[serde(rename_all = "camelCase")]
pub struct CopyReport {
    pub items_created: u32,
    pub groups_created: u32,
    pub passkey_links: u32,
    /// Targets that were deleted meanwhile (or lie in the trash) and were skipped.
    pub skipped_missing: u32,
}

fn invalid(reason: &str) -> HaexError {
    HaexError::InvalidInput {
        reason: reason.to_string(),
    }
}

/// The columns of an entry that a copy takes over.
struct Columns {
    title: Option<String>,
    username: Option<String>,
    password: Option<String>,
    note: Option<String>,
    icon: Option<String>,
    color: Option<String>,
    url: Option<String>,
    otp_secret: Option<String>,
    otp_digits: Option<i64>,
    otp_period: Option<i64>,
    otp_algorithm: Option<String>,
    expires_at: Option<String>,
    autofill_aliases: Option<String>,
    /// The haex-vault function the entry belongs to (Z14); a copy keeps it, so the copy of a storage's
    /// credentials is as hidden from extensions as the original.
    owner: Option<String>,
    /// `login` or `pass` (spec 092); a copy has the type of its original.
    kind: String,
}

fn columns(q: &mut impl Query, item_id: &str) -> Result<Option<Columns>> {
    q.query_row(
        "SELECT title, username, password, note, icon, color, url, otp_secret, otp_digits, \
                otp_period, otp_algorithm, expires_at, autofill_aliases, owner, kind \
         FROM haex_passwords_item_details WHERE id = ?1",
        params![item_id],
        |r| {
            Ok(Columns {
                title: r.get(0)?,
                username: r.get(1)?,
                password: r.get(2)?,
                note: r.get(3)?,
                icon: r.get(4)?,
                color: r.get(5)?,
                url: r.get(6)?,
                otp_secret: r.get(7)?,
                otp_digits: r.get(8)?,
                otp_period: r.get(9)?,
                otp_algorithm: r.get(10)?,
                expires_at: r.get(11)?,
                autofill_aliases: r.get(12)?,
                owner: r.get(13)?,
                kind: r.get(14)?,
            })
        },
    )
    .map_err(Into::into)
}

/// The value of a copy for a field that may point at the original: the placeholder when asked and
/// the original has a value, else the value itself.
fn value_or_reference(
    source: &str,
    value: Option<String>,
    as_reference: bool,
    kind: RefKind,
) -> Option<String> {
    match value {
        Some(text) if as_reference && !text.is_empty() => build_token(source, &kind).or(Some(text)),
        other => other,
    }
}

/// The typed fields and the codes of a pass (spec 092): the copy has the same start, kind and
/// parent, new code rows, and no `source_id`, so it is not taken for the imported file itself.
fn copy_pass(tx: &mut CrdtTransaction<'_>, source: &str, id: &str) -> Result<()> {
    tx.execute(
        concat!(
            "INSERT INTO haex_passwords_pass_details \
             (id, item_id, pass_kind, start_date, start_at, start_zone, parent_id) \
             SELECT ",
            row_id_sql!("haex_passwords_pass_details", "?2"),
            ", ?2, pass_kind, start_date, start_at, start_zone, parent_id \
             FROM haex_passwords_pass_details WHERE item_id = ?1"
        ),
        params![source, id],
    )?;
    let codes = tx.query_map(
        "SELECT format, value, label, position, flag FROM haex_passwords_pass_barcodes \
         WHERE item_id = ?1 ORDER BY position, id",
        params![source],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        },
    )?;
    for (format, value, label, position, flag) in codes {
        tx.execute(
            "INSERT INTO haex_passwords_pass_barcodes \
             (id, item_id, format, value, label, position, flag) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![Uuid::new_v4().to_string(), id, format, value, label, position, flag],
        )?;
    }
    Ok(())
}

/// Copies one entry; `None` when it is gone, else the number of passkey links the copy got.
fn copy_item(
    tx: &mut CrdtTransaction<'_>,
    source: &str,
    into: Option<&str>,
    title: Option<String>,
    options: &CopyOptions,
) -> Result<Option<u32>> {
    let Some(stored) = columns(tx, source)? else {
        return Ok(None);
    };
    let id = Uuid::new_v4().to_string();
    let now = clock::now();
    let username = value_or_reference(
        source,
        stored.username,
        options.username_as_reference,
        RefKind::Username,
    );
    let password = value_or_reference(
        source,
        stored.password,
        options.password_as_reference,
        RefKind::Password,
    );
    tx.execute(
        "INSERT INTO haex_passwords_item_details \
         (id, title, username, password, note, icon, color, url, otp_secret, otp_digits, \
          otp_period, otp_algorithm, expires_at, autofill_aliases, created_at, updated_at, owner, \
          kind) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15, ?16, ?17)",
        params![
            id,
            title.or(stored.title),
            username,
            password,
            stored.note,
            stored.icon,
            stored.color,
            stored.url,
            stored.otp_secret,
            stored.otp_digits,
            stored.otp_period,
            stored.otp_algorithm,
            stored.expires_at,
            stored.autofill_aliases,
            now,
            stored.owner,
            stored.kind,
        ],
    )?;
    if stored.kind == super::kind::EntryType::PASS {
        copy_pass(tx, source, &id)?;
    }
    let names = tags::names_of_item(tx, source)?;
    tags::set_item_tags(tx, &id, &names)?;
    let fields = tx.query_map(
        "SELECT key, value FROM haex_passwords_item_key_values WHERE item_id = ?1 ORDER BY rowid",
        params![source],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
    )?;
    for (key, value) in fields {
        tx.execute(
            "INSERT INTO haex_passwords_item_key_values (id, item_id, key, value, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![Uuid::new_v4().to_string(), id, key, value, now],
        )?;
    }
    if let Some(group) = into {
        tx.execute(
            concat!(
                "INSERT INTO haex_passwords_group_items (id, item_id, group_id) VALUES (",
                row_id_sql!("haex_passwords_group_items", "?1"),
                ", ?1, ?2)"
            ),
            params![id, group],
        )?;
    }
    let attachments = tx.query_map(
        "SELECT binary_hash, file_name FROM haex_passwords_item_binaries \
         WHERE item_id = ?1 ORDER BY rowid",
        params![source],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    for (hash, file_name) in attachments {
        tx.execute(
            "INSERT INTO haex_passwords_item_binaries (id, item_id, binary_hash, file_name) \
             VALUES (?1, ?2, ?3, ?4)",
            params![Uuid::new_v4().to_string(), id, hash, file_name],
        )?;
    }
    if options.history {
        copy_history(tx, source, &id)?;
    }
    // A passkey is never copied by value (that would clone an authenticator, FR-046): with
    // "Passkeys per Verweis" the copy shows each passkey of the original, its own and the linked
    // ones, by a link (research R6).
    let mut links = 0;
    if options.passkeys_as_links == Some(true) {
        for passkey in passkey_links::shown_passkey_ids(tx, source)? {
            passkey_links::link(tx, &id, &passkey)?;
            links += 1;
        }
    }
    // The copy's own state on top (with "Verlauf übernehmen" off, its first state).
    snapshots::take_snapshot(tx, &id)?;
    Ok(Some(links))
}

/// The history states of `source` as states of `target`, with new ids and their attachments.
fn copy_history(tx: &mut CrdtTransaction<'_>, source: &str, target: &str) -> Result<()> {
    let states = tx.query_map(
        "SELECT id, snapshot_data, created_at, modified_at FROM haex_passwords_item_snapshots \
         WHERE item_id = ?1 ORDER BY rowid",
        params![source],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        },
    )?;
    for (old_id, data, created_at, modified_at) in states {
        let new_id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO haex_passwords_item_snapshots \
             (id, item_id, snapshot_data, created_at, modified_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![new_id, target, data, created_at, modified_at],
        )?;
        let files = tx.query_map(
            "SELECT binary_hash, file_name FROM haex_passwords_snapshot_binaries \
             WHERE snapshot_id = ?1",
            params![old_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )?;
        for (hash, file_name) in files {
            tx.execute(
                "INSERT INTO haex_passwords_snapshot_binaries \
                 (id, snapshot_id, binary_hash, file_name) VALUES (?1, ?2, ?3, ?4)",
                params![Uuid::new_v4().to_string(), new_id, hash, file_name],
            )?;
        }
    }
    Ok(())
}

/// Copies `targets` into `into` (`None` is the top level) in the caller's transaction.
pub fn copy(
    tx: &mut CrdtTransaction<'_>,
    targets: &[Target],
    into: Option<&str>,
    options: &CopyOptions,
) -> Result<CopyReport> {
    if let CopyTitle::Exact(_) = options.title {
        let single_entry = targets.len() == 1 && targets[0].kind == TargetKind::Item;
        if !single_entry {
            return Err(invalid("options.title"));
        }
    }
    if let Some(group) = into {
        let exists = tx
            .query_row(
                "SELECT COUNT(*) FROM haex_passwords_groups WHERE id = ?1",
                params![group],
                |r| r.get::<_, i64>(0),
            )?
            .unwrap_or(0)
            > 0;
        if !exists {
            return Err(HaexError::PasswordsNotFound);
        }
        if group == TRASH_GROUP_ID || is_in_trash(tx, group)? {
            return Err(HaexError::PasswordsIntoTrash);
        }
    }
    let mut report = CopyReport::default();
    for target in &super::trash::outermost(tx, targets)? {
        match target.kind {
            TargetKind::Item => {
                // A deleted entry, or one in the trash, is skipped and counted.
                let live = item_state(tx, &target.id)?.is_some_and(|s| !s.in_trash);
                if !live {
                    report.skipped_missing += 1;
                    continue;
                }
                // The two apps' sides hold for a copy as for a move (spec 092, Phase W).
                if let Some(stored) = columns(tx, &target.id)? {
                    groups::check_place(tx, &EntryType::parse(&stored.kind), into)?;
                }
                let title = match &options.title {
                    CopyTitle::Exact(title) => Some(title.clone()),
                    CopyTitle::Suffix(suffix) => {
                        let base = columns(tx, &target.id)?.and_then(|c| c.title);
                        let titled = format!("{}{suffix}", base.unwrap_or_default());
                        Some(titled).filter(|t| !t.trim().is_empty())
                    }
                };
                if let Some(links) = copy_item(tx, &target.id, into, title, options)? {
                    report.items_created += 1;
                    report.passkey_links += links;
                }
            }
            TargetKind::Group => {
                if !group_exists_outside_trash(tx, &target.id)? {
                    report.skipped_missing += 1;
                    continue;
                }
                groups::check_folder_place(tx, &target.id, into)?;
                let suffix = match &options.title {
                    CopyTitle::Suffix(suffix) => suffix.as_str(),
                    CopyTitle::Exact(_) => "",
                };
                copy_group(tx, &target.id, into, suffix, options, &mut report)?;
            }
        }
    }
    Ok(report)
}
