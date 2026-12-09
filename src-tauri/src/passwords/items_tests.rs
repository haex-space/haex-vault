//! Tests for the entries (spec 034, US1, FR-001/002/003/026, research R7 and R15) against a real
//! temporary vault: creating, the overview without secrets, the detail with flags, partial updates
//! with the conflict check, and the TOTP values that may arrive invalid.

// The tests read raw columns that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods, clippy::redundant_closure)]

use haex_crdt::rusqlite::params;
use haex_crdt::Database;

use super::items::{self, otp_params_of};
use super::model::{ItemInput, ItemPatch, KeyValueInput, KeyValuePatch, OtpState, Patch};
use super::test_support::{open_test_vault, MARKER};
use crate::error::HaexError;
use crate::storage::query;

#[path = "items_create_and_overview_tests.rs"]
mod create_and_overview;
#[path = "items_otp_and_defaults_tests.rs"]
mod otp_and_defaults;
#[path = "items_patches_tests.rs"]
mod patches;

fn write<R>(
    db: &Database,
    f: impl FnOnce(&mut haex_crdt::CrdtTransaction<'_>) -> crate::error::Result<R>,
) -> crate::error::Result<R> {
    db.write(|tx| f(tx).map_err(haex_crdt::Error::from))
        .map_err(HaexError::from)
}

fn read<R>(
    db: &Database,
    f: impl FnOnce(&mut query::Reader<'_, '_>) -> crate::error::Result<R>,
) -> crate::error::Result<R> {
    query::read(db, |q| f(q).map_err(haex_crdt::Error::from)).map_err(HaexError::from)
}

fn full_input() -> ItemInput {
    ItemInput {
        title: Some("Mail".to_string()),
        username: Some("alice".to_string()),
        password: Some(format!("{MARKER}-password")),
        note: Some(format!("{MARKER}-note")),
        url: Some("https://example.invalid".to_string()),
        icon: Some("lucide:mail".to_string()),
        color: Some("#336699".to_string()),
        expires_at: Some("2030-01-31".to_string()),
        otp_secret: Some("JBSWY3DPEHPK3PXP".to_string()),
        otp_digits: Some(8),
        otp_period: Some(60),
        otp_algorithm: Some("SHA256".to_string()),
        autofill_aliases: Some("{\"username\":[\"login\"]}".to_string()),
        tags: vec!["Work".to_string(), "work ".to_string(), "Bank".to_string()],
        key_values: vec![
            KeyValueInput {
                key: "PIN".to_string(),
                value: Some(format!("{MARKER}-pin")),
            },
            KeyValueInput {
                key: "  ".to_string(),
                value: Some("dropped".to_string()),
            },
        ],
    }
}

fn create(db: &Database, input: &ItemInput) -> String {
    write(db, |tx| items::create_item(tx, input, None)).expect("create")
}

fn raw(db: &Database, sql: &str, id: &str) -> Option<String> {
    db.with_connection(|conn| {
        Ok(conn.query_row(sql, params![id], |r| r.get::<_, Option<String>>(0))?)
    })
    .expect("raw read")
}

fn detail(db: &Database, id: &str) -> super::model::ItemDetail {
    read(db, |q| items::get_item(q, id))
        .expect("get")
        .expect("exists")
}
