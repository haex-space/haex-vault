//! A protected kind of device-local data cannot be reached from an extension (spec 112 FR-006, SC-004).
//! Every table of a protected kind, by name and by every way a statement can name it, is refused as a
//! core table; the authorizer and the statement check stand between an extension and these tables
//! whatever the registry says, so no route of an extension reaches the keys, the journals or the
//! ratchet state of the chat.

// These tests read what the CRDT layer wrote.
#![allow(clippy::disallowed_methods)]

use serde_json::json;
use std::sync::Arc;

use crate::extensions::sql::exec::{prepare_unchecked, run, Limits};
use crate::extensions::sql::test_support::setup;
use crate::local_data::registry::{kind_def, TABLES};
use crate::local_data::Class;

const CORE_REFUSED: u16 = 1000;
const DATABASE_ERROR: u16 = 2000;

fn protected_tables() -> Vec<&'static str> {
    TABLES
        .iter()
        .filter(|(_, kind)| kind_def(kind).is_some_and(|def| def.class == Class::Protected))
        .map(|(table, _)| *table)
        .collect()
}

#[test]
fn an_extension_cannot_read_write_or_change_a_table_of_a_protected_kind() {
    let s = setup();
    for table in protected_tables() {
        for statement in [
            format!("SELECT * FROM {table}"),
            format!("SELECT * FROM main.{table}"),
            format!("SELECT * FROM \"{table}\""),
            format!("SELECT count(*) FROM t:pages WHERE EXISTS (SELECT 1 FROM {table})"),
            format!("DELETE FROM {table}"),
            format!("UPDATE {table} SET rowid = rowid"),
            format!("INSERT INTO {table} DEFAULT VALUES"),
            format!("DROP TABLE {table}"),
            format!("ALTER TABLE {table} RENAME TO stolen"),
        ] {
            let error = s
                .sql(&statement, json!([]))
                .expect_err(&format!("`{statement}` must be refused"));
            assert_eq!(
                error.code.as_u16(),
                CORE_REFUSED,
                "`{statement}` is refused as something else: {error:?}"
            );

            let checked = prepare_unchecked(&statement, Vec::new());
            let error = run(
                &s.vault,
                Arc::clone(&s.policy),
                &Limits::default(),
                vec![checked],
            )
            .expect_err(&format!("authorizer must refuse `{statement}`"));
            assert!(
                matches!(error.code.as_u16(), CORE_REFUSED | DATABASE_ERROR),
                "authorizer refuses `{statement}` as something else: {error:?}"
            );
        }
    }
}
