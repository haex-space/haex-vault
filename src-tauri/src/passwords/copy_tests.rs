//! Spec 036, FR-015, FR-022 (research R7): copying entries and folders in one transaction.
// These tests read raw vault state that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods, clippy::redundant_closure)]

use haex_crdt::rusqlite::params;
use haex_crdt::Database;

use super::copy::{copy, CopyOptions, CopyReport, CopyTitle};
use super::model::{ItemInput, KeyValueInput, Target, TargetKind};
use super::test_support::open_test_vault;
use super::{binaries, groups, items, trash};
use crate::error::HaexError;

#[path = "copy_folders_tests.rs"]
mod folders;
#[path = "copy_options_and_limits_tests.rs"]
mod options_and_limits;
#[path = "copy_single_entries_tests.rs"]
mod single_entries;

fn write<R>(
    db: &Database,
    f: impl FnOnce(&mut haex_crdt::CrdtTransaction<'_>) -> crate::error::Result<R>,
) -> crate::error::Result<R> {
    db.write(|tx| f(tx).map_err(haex_crdt::Error::from))
        .map_err(HaexError::from)
}

fn count(db: &Database, sql: &str) -> i64 {
    db.with_connection(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .expect("count")
}

fn text(db: &Database, sql: &str, id: &str) -> Option<String> {
    db.with_connection(|c| Ok(c.query_row(sql, params![id], |r| r.get(0))?))
        .expect("text")
}

fn options(title: CopyTitle) -> CopyOptions {
    CopyOptions {
        title,
        history: false,
        username_as_reference: false,
        password_as_reference: false,
        passkeys_as_links: None,
    }
}

fn suffix() -> CopyOptions {
    options(CopyTitle::Suffix(" – Kopie".to_string()))
}

fn item_target(id: &str) -> Target {
    Target {
        kind: TargetKind::Item,
        id: id.to_string(),
    }
}

fn group_target(id: &str) -> Target {
    Target {
        kind: TargetKind::Group,
        id: id.to_string(),
    }
}

fn full_item(db: &Database, title: &str, group: Option<&str>) -> String {
    write(db, |tx| {
        items::create_item(
            tx,
            &ItemInput {
                title: Some(title.to_string()),
                username: Some("anna".to_string()),
                password: Some("geheim".to_string()),
                url: Some("https://example.invalid".to_string()),
                note: Some("note".to_string()),
                otp_secret: Some("JBSWY3DPEHPK3PXP".to_string()),
                expires_at: Some("2030-01-01".to_string()),
                icon: Some("lucide:key".to_string()),
                color: Some("#ff0000".to_string()),
                autofill_aliases: Some("{}".to_string()),
                tags: vec!["work".to_string()],
                key_values: vec![KeyValueInput {
                    key: "PIN".to_string(),
                    value: Some("1234".to_string()),
                }],
                ..ItemInput::default()
            },
            group,
        )
    })
    .expect("item")
}

fn copy_ids(db: &Database, original: &str) -> Vec<String> {
    db.with_connection(|c| {
        let mut stmt =
            c.prepare("SELECT id FROM haex_passwords_item_details WHERE id <> ?1 ORDER BY rowid")?;
        let ids = stmt
            .query_map(params![original], |r| r.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(ids)
    })
    .expect("ids")
}
