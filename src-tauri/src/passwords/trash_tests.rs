//! Tests for the trash (spec 034, US4, FR-015, FR-016, research R3): deleting moves into the trash
//! and remembers the place, restoring returns it, deleting in the trash removes an entry with
//! everything that hangs on it (children first, every row with its own delete marker), and the trash
//! row itself is created on demand.

// The tests read raw columns that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods, clippy::redundant_closure)]

use haex_crdt::rusqlite::params;
use haex_crdt::Database;
use zeroize::Zeroizing;

use super::groups;
use super::items;
use super::model::{ItemInput, KeyValueInput, Target, TargetKind};
use super::passkeys::{self, PasskeyInput};
use super::test_support::open_test_vault;
use super::trash;
use crate::error::HaexError;

#[path = "trash_deleting_for_good_tests.rs"]
mod deleting_for_good;
#[path = "trash_trashing_and_restoring_tests.rs"]
mod trashing_and_restoring;

fn write<R>(
    db: &Database,
    f: impl FnOnce(&mut haex_crdt::CrdtTransaction<'_>) -> crate::error::Result<R>,
) -> crate::error::Result<R> {
    db.write(|tx| f(tx).map_err(haex_crdt::Error::from))
        .map_err(HaexError::from)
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

fn group(db: &Database, name: &str, parent: Option<&str>) -> String {
    write(db, |tx| {
        groups::create_group(tx, name, None, None, None, parent)
    })
    .expect("group")
}

fn item_in(db: &Database, group_id: Option<&str>) -> String {
    write(db, |tx| {
        items::create_item(
            tx,
            &ItemInput {
                title: Some("Entry".to_string()),
                tags: vec!["work".to_string()],
                key_values: vec![KeyValueInput {
                    key: "PIN".to_string(),
                    value: Some("1234".to_string()),
                }],
                ..ItemInput::default()
            },
            group_id,
        )
    })
    .expect("item")
}

fn count(db: &Database, sql: &str) -> i64 {
    db.with_connection(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .expect("count")
}

fn cell(db: &Database, sql: &str, arg: &str) -> Option<String> {
    db.with_connection(|c| Ok(c.query_row(sql, params![arg], |r| r.get::<_, Option<String>>(0))?))
        .expect("cell")
}

fn markers(db: &Database, table: &str) -> i64 {
    count(
        db,
        &format!("SELECT COUNT(*) FROM haex_deleted_rows WHERE table_name = '{table}'"),
    )
}

fn passkey(item: &str) -> PasskeyInput {
    PasskeyInput {
        item_id: Some(item.to_string()),
        credential_id: format!("cred-{item}"),
        relying_party_id: "example.com".to_string(),
        relying_party_name: None,
        user_name: None,
        user_display_name: None,
        user_handle: "dXNlcg==".to_string(),
        private_key: Zeroizing::new("private".to_string()),
        public_key: "public".to_string(),
        algorithm: -7,
        sign_count: 0,
        is_discoverable: true,
        icon: None,
        color: None,
        nickname: None,
        created_at: None,
        last_used_at: None,
    }
}

/// An entry with every kind of child: a passkey, an attachment, a snapshot with an attachment.
fn full_entry(db: &Database) -> String {
    let id = item_in(db, None);
    write(db, |tx| passkeys::insert(tx, &passkey(&id)).map(|_| ())).expect("passkey");
    db.write(|tx| {
        tx.execute(
            "INSERT INTO haex_passwords_binaries (hash, data, size) VALUES ('h-attach', x'01', 1)",
            &[],
        )?;
        tx.execute(
            "INSERT INTO haex_passwords_binaries (hash, data, size) VALUES ('h-snap', x'02', 1)",
            &[],
        )?;
        tx.execute(
            "INSERT INTO haex_passwords_item_binaries (id, item_id, binary_hash, file_name) \
             VALUES ('ib1', ?1, 'h-attach', 'a.txt')",
            params![id],
        )?;
        tx.execute(
            "INSERT INTO haex_passwords_item_snapshots (id, item_id, snapshot_data, modified_at) \
             VALUES ('s1', ?1, '{}', '2026-10-01T10:00:00.000Z')",
            params![id],
        )?;
        tx.execute(
            "INSERT INTO haex_passwords_snapshot_binaries (id, snapshot_id, binary_hash, file_name) \
             VALUES ('sb1', 's1', 'h-snap', 'old.txt')",
            &[],
        )?;
        Ok(())
    })
    .expect("children");
    id
}
