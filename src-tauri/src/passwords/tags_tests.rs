//! Tests for tags (spec 034, FR-011, research R2): one tag per folded name, rename without a
//! collision, bulk add and remove, delete with its links.

// The tests read raw columns that the CRDT write path does not expose.
#![allow(clippy::disallowed_methods, clippy::redundant_closure)]

use haex_crdt::rusqlite::params;
use haex_crdt::Database;

use super::ids::tag_id;
use super::items;
use super::model::ItemInput;
use super::tags;
use super::test_support::open_test_vault;
use crate::error::HaexError;
use crate::storage::query;

#[path = "tags_merge_tests.rs"]
mod merge;
#[path = "tags_merge_names_tests.rs"]
mod merge_names;
#[path = "tags_naming_and_editing_tests.rs"]
mod naming_and_editing;
#[path = "tags_reconcile_and_groups_tests.rs"]
mod reconcile_and_groups;

fn write<R>(
    db: &Database,
    f: impl FnOnce(&mut haex_crdt::CrdtTransaction<'_>) -> crate::error::Result<R>,
) -> crate::error::Result<R> {
    db.write(|tx| f(tx).map_err(haex_crdt::Error::from))
        .map_err(HaexError::from)
}

fn item_with(db: &Database, tag_names: &[&str]) -> String {
    let input = ItemInput {
        tags: tag_names.iter().map(|n| n.to_string()).collect(),
        ..ItemInput::default()
    };
    write(db, |tx| items::create_item(tx, &input, None)).expect("item")
}

fn tag_names_of(db: &Database, item_id: &str) -> Vec<String> {
    query::read(db, |q| tags::names_of_item(q, item_id).map_err(Into::into)).expect("names")
}

fn count(db: &Database, sql: &str) -> i64 {
    db.with_connection(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .expect("count")
}

fn reason_of<R: std::fmt::Debug>(result: crate::error::Result<R>) -> String {
    match result {
        Err(HaexError::InvalidInput { reason }) => reason,
        other => panic!("expected InvalidInput, got {other:?}"),
    }
}

/// Two tags with equal names under different ids, as a rename race between two devices leaves them.
fn duplicate_tags(db: &Database) -> (String, String, String, String) {
    let a = item_with(db, &[]);
    let b = item_with(db, &[]);
    write(db, |tx| {
        for (id, name) in [("tag-aaa", "Work"), ("tag-zzz", "work")] {
            tx.execute(
                "INSERT INTO haex_passwords_tags (id, name, created_at) VALUES (?1, ?2, 'x')",
                params![id, name],
            )?;
        }
        tx.execute(
            "INSERT INTO haex_passwords_item_tags (id, item_id, tag_id) VALUES ('l1', ?1, 'tag-aaa')",
            params![a],
        )?;
        tx.execute(
            "INSERT INTO haex_passwords_item_tags (id, item_id, tag_id) VALUES ('l2', ?1, 'tag-zzz')",
            params![a],
        )?;
        tx.execute(
            "INSERT INTO haex_passwords_item_tags (id, item_id, tag_id) VALUES ('l3', ?1, 'tag-zzz')",
            params![b],
        )?;
        Ok(())
    })
    .expect("duplicates");
    (a, b, "tag-aaa".to_string(), "tag-zzz".to_string())
}

fn tag_count_of(db: &Database, name: &str) -> i64 {
    count(
        db,
        &format!("SELECT COUNT(*) FROM haex_passwords_tags WHERE name = '{name}'"),
    )
}

fn sorted_names(db: &Database, item_id: &str) -> Vec<String> {
    let mut names = tag_names_of(db, item_id);
    names.sort();
    names
}

fn merge(db: &Database, source: &str, target: &str) -> crate::error::Result<()> {
    let source = vec![source.to_owned()];
    let target = vec![target.to_owned()];
    write(db, |tx| tags::merge_tags(tx, &source, &target, None))
}

fn merge_named(db: &Database, source: &str, target: &str, name: &str) -> crate::error::Result<()> {
    let source = vec![source.to_owned()];
    let target = vec![target.to_owned()];
    write(db, |tx| tags::merge_tags(tx, &source, &target, Some(name)))
}

fn name_of_tag(db: &Database, id: &str) -> String {
    db.with_connection(|c| {
        Ok(c.query_row(
            "SELECT name FROM haex_passwords_tags WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )?)
    })
    .expect("name")
}
