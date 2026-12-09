//! Service-level tests of passes (spec 092, T026): a pass is written in one transaction with all its
//! parts, the start has one shape at a time, the conflict token works, the type never changes,
//! and a missing detail row reads as `other`.

// The tests read and write raw columns that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods, clippy::redundant_closure)]

use std::sync::Arc;

use haex_crdt::Database;

use super::model::{CodeInput, CodeView, PassInput, PassKind, PassPatch, Start};
use crate::error::HaexError;
use crate::passwords::access::Caller;
use crate::passwords::groups;
use crate::passwords::kind::EntryType;
use crate::passwords::model::{ItemInput, ItemPatch, KeyValueInput, Patch};
use crate::passwords::service::PasswordsService;
use crate::passwords::test_support::open_test_vault;
use crate::vault_gate::VaultGate;

#[path = "pass_codes_tests.rs"]
mod codes;
#[path = "pass_creating_and_start_tests.rs"]
mod creating_and_start;
#[path = "pass_drawing_and_copying_tests.rs"]
mod drawing_and_copying;
#[path = "pass_hierarchy_and_access_tests.rs"]
mod hierarchy_and_access;
#[path = "pass_types_and_tokens_tests.rs"]
mod types_and_tokens;

const MARKER: &str = "SECRET-MARKER-pass-service";

fn setup() -> (tempfile::TempDir, Arc<Database>, PasswordsService) {
    let (dir, db) = open_test_vault();
    let db = Arc::new(db);
    let vault = VaultGate::new().vault_db(db.clone()).expect("vault");
    (dir, db, PasswordsService::new(vault))
}

fn count(db: &Database, sql: &str) -> i64 {
    db.with_connection(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .expect("count")
}

fn kind_of(db: &Database, id: &str) -> String {
    db.with_connection(|c| {
        Ok(c.query_row(
            "SELECT kind FROM haex_passwords_item_details WHERE id = ?1",
            [id],
            |r| r.get(0),
        )?)
    })
    .expect("kind")
}

fn code(format: &str, value: &str, position: i64) -> CodeInput {
    CodeInput {
        id: None,
        format: format.to_owned(),
        value: value.to_owned(),
        label: None,
        position,
        flag: None,
    }
}

fn as_input(c: &CodeView) -> CodeInput {
    CodeInput {
        id: Some(c.id.clone()),
        format: c.format.clone(),
        value: c.value.clone(),
        label: c.label.clone(),
        position: c.position,
        flag: None,
    }
}

fn concert() -> PassInput {
    PassInput {
        title: Some("Concert".to_owned()),
        note: Some("Block B".to_owned()),
        url: Some("https://tickets.example.org".to_owned()),
        pass_kind: PassKind::Ticket,
        start: Some(Start::At {
            at: "2026-11-14T20:00:00+00:00".to_owned(),
            zone: "Europe/London".to_owned(),
        }),
        expires_at: Some("2026-11-15".to_owned()),
        codes: vec![code("qr", MARKER, 0), code("code128", "ABC-123", 1)],
        key_values: vec![KeyValueInput {
            key: "Seat".to_owned(),
            value: Some("14C".to_owned()),
        }],
        tag_names: vec!["Ticket".to_owned()],
        ..PassInput::default()
    }
}

fn stands(db: &Database, id: &str) -> usize {
    db.with_connection(|c| {
        Ok(c.query_row(
            "SELECT COUNT(*) FROM haex_passwords_item_snapshots WHERE item_id = ?1",
            [id],
            |r| r.get::<_, i64>(0),
        )?)
    })
    .expect("stands") as usize
}

fn token(detail: &crate::passwords::model::ItemDetail) -> String {
    detail.header.updated_at.clone().expect("token")
}

fn title(t: &str) -> PassPatch {
    PassPatch {
        title: Patch::Set(t.to_owned()),
        ..PassPatch::default()
    }
}

fn refusal(result: &Result<crate::passwords::model::ItemDetail, HaexError>) -> Option<&str> {
    match result {
        Err(HaexError::PassRefused { code, .. }) => Some(code),
        _ => None,
    }
}
