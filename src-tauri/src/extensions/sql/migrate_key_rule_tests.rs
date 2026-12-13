//! The key rule of haex-crdt for the synced tables of an extension (spec 118, FR-005a): a
//! migration whose table breaks it is refused, names the table and changes nothing; a migration
//! may derive the keys of its rows with `crdt_derived_id`.

use haex_crdt::rusqlite::types::Value;

use super::*;

/// The refusal of `migrate`, which must name `table`.
fn refused_naming(s: &Setup, table: &str) -> BridgeError {
    match migrate(s) {
        Err(MigrationError::Refused { error, .. }) => {
            assert!(
                error.message.contains(&t(table)),
                "the error names {table}: {}",
                error.message
            );
            *error
        }
        other => panic!("the migration must be refused, got {other:?}"),
    }
}

#[test]
fn a_synced_table_keyed_by_two_columns_is_refused_and_nothing_changes() {
    let s = setup();
    add(
        &s,
        0,
        "0000_pairs",
        "CREATE TABLE t:pairs (a TEXT NOT NULL, b TEXT NOT NULL, PRIMARY KEY (a, b))",
    );
    let error = refused_naming(&s, "t:pairs");
    assert!(
        error.message.contains("several columns"),
        "{}",
        error.message
    );
    assert!(!table_exists(&s, "t:pairs"), "the migration rolled back");
    // Nothing was journaled: the next start refuses it again.
    refused_naming(&s, "t:pairs");
}

#[test]
fn a_synced_table_whose_key_admits_null_is_refused() {
    let s = setup();
    add(
        &s,
        0,
        "0000_pages",
        "CREATE TABLE t:notes (id TEXT PRIMARY KEY, body TEXT)",
    );
    let error = refused_naming(&s, "t:notes");
    assert!(error.message.contains("NULL"), "{}", error.message);
    assert!(!table_exists(&s, "t:notes"));
}

#[test]
fn a_migration_may_derive_the_keys_of_its_rows() {
    const NAMESPACE: &str = "5b6e8d2a-4f3c-4e1a-9b7d-2c8f0e6a1d34";
    let s = setup();
    add(
        &s,
        0,
        "0000_tags",
        &format!(
            "CREATE TABLE t:tags (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL UNIQUE);\
             --> statement-breakpoint\n\
             INSERT INTO t:tags (id, name) VALUES (crdt_derived_id('{NAMESPACE}', 'red'), 'red')"
        ),
    );
    migrate(&s).expect("the migration applies");
    let expected = haex_crdt::derived_id(
        &Uuid::parse_str(NAMESPACE).expect("namespace"),
        &[Value::Text("red".into())],
    )
    .expect("derived id");
    let id: String =
        s.db.with_connection(move |c| {
            Ok(
                c.query_row(&t("SELECT id FROM t:tags WHERE name = 'red'"), [], |r| {
                    r.get(0)
                })?,
            )
        })
        .expect("read the row");
    assert_eq!(id, expected.to_string());
}
