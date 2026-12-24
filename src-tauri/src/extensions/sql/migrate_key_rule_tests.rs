//! The key rules of haex-crdt for synced extension tables (spec 118, FR-005a): a migration whose
//! table breaks them is refused, names the table and changes nothing; a migration may derive the
//! keys of its rows with `crdt_derived_id`.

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
        error.message.contains("exactly one primary-key column"),
        "{}",
        error.message
    );
    assert!(!table_exists(&s, "t:pairs"), "the migration rolled back");
    // Nothing was journaled: the next start refuses it again.
    refused_naming(&s, "t:pairs");
}

#[test]
fn a_synced_table_keyed_by_a_foreign_key_is_refused() {
    let s = setup();
    add(
        &s,
        0,
        "0000_parents",
        "CREATE TABLE t:parents (id TEXT PRIMARY KEY NOT NULL)",
    );
    add(
        &s,
        1,
        "0001_children",
        "CREATE TABLE t:children (parent_id TEXT PRIMARY KEY NOT NULL REFERENCES t:parents(id))",
    );
    let error = refused_naming(&s, "t:children");
    assert!(error.message.contains("may not be a foreign key"));
    assert!(!table_exists(&s, "t:children"), "the migration rolled back");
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
            "CREATE TABLE t:tags (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL);\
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

fn index_exists_named(s: &Setup, name: &str) -> bool {
    s.count(&format!(
        "SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name = '{}'",
        t(name)
    )) > 0
}

const EVENTS: &str =
    "CREATE TABLE `t:events` (`id` text PRIMARY KEY NOT NULL, `uid` text NOT NULL, \
                      `alias` text);--> statement-breakpoint\n";

#[test]
fn a_unique_index_over_required_columns_becomes_a_merge_index_that_a_later_migration_can_drop() {
    let s = setup();
    add(
        &s,
        0,
        "0000_events",
        &format!("{EVENTS}CREATE UNIQUE INDEX `t:events_uid_unique` ON `t:events` (`uid`);"),
    );
    migrate(&s).expect("the migration applies");
    assert!(index_exists_named(&s, "t:events_uid_unique_vault_merge"));
    assert!(!index_exists_named(&s, "t:events_uid_unique"));

    add(
        &s,
        1,
        "0001_drop",
        "DROP INDEX `t:events_uid_unique`;--> statement-breakpoint\n\
         CREATE UNIQUE INDEX `t:events_uid_merge` ON `t:events` (`uid`);",
    );
    migrate(&s).expect("the old name still names the index");
    assert!(!index_exists_named(&s, "t:events_uid_unique_vault_merge"));
    assert!(index_exists_named(&s, "t:events_uid_merge"));

    add(&s, 2, "0002_drop", "DROP INDEX IF EXISTS `t:events_uid`;");
    migrate(&s).expect("the migration applies");
    assert!(
        index_exists_named(&s, "t:events_uid_merge"),
        "an index the extension named itself is not the renamed one"
    );
}

#[test]
fn an_extension_may_not_take_the_name_of_a_renamed_index() {
    let s = setup();
    add(
        &s,
        0,
        "0000_events",
        &format!("{EVENTS}CREATE INDEX `t:events_uid_vault_merge` ON `t:events` (`alias`);"),
    );
    let Err(MigrationError::Refused { error, .. }) = migrate(&s) else {
        panic!("the reserved name must be refused");
    };
    assert!(error.message.contains("_vault_merge"), "{}", error.message);
}

#[test]
fn a_device_local_table_of_a_synced_migration_may_have_any_key() {
    let s = setup();
    add(
        &s,
        0,
        "0000_pairs",
        "CREATE TABLE t:pairs_no_sync (a TEXT, b TEXT, PRIMARY KEY (a, b))",
    );
    migrate(&s).expect("the migration applies");
    assert!(table_exists(&s, "t:pairs_no_sync"));
}

#[test]
fn a_unique_index_with_an_optional_column_or_on_a_device_local_table_keeps_its_name() {
    let s = setup();
    add(
        &s,
        0,
        "0000_events",
        &format!(
            "{EVENTS}CREATE UNIQUE INDEX `t:events_alias` ON `t:events` (`alias`);\
             --> statement-breakpoint\n\
             CREATE TABLE `t:seen_no_sync` (`id` text PRIMARY KEY NOT NULL, `k` text NOT NULL);--> statement-breakpoint\n\
             CREATE UNIQUE INDEX `t:seen_k` ON `t:seen_no_sync` (`k`);"
        ),
    );
    migrate(&s).expect("the migration applies");
    assert!(index_exists_named(&s, "t:events_alias"));
    assert!(index_exists_named(&s, "t:seen_k"));
}

#[test]
fn a_unique_rule_that_cannot_be_a_merge_index_is_refused() {
    for (rule, statement) in [
        (
            "inline",
            "CREATE TABLE t:tags (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL UNIQUE)",
        ),
        (
            "partial",
            "CREATE TABLE t:tags (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL);\
             --> statement-breakpoint\n\
             CREATE UNIQUE INDEX t:tags_x ON t:tags (name) WHERE name <> ''",
        ),
    ] {
        let s = setup();
        add(&s, 0, "0000_tags", statement);
        refused_naming(&s, "t:tags");
        assert!(!table_exists(&s, "t:tags"), "{rule}: rolled back");
    }
}
