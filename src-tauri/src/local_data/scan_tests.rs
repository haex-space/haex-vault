//! Sizes and presence (spec 112 R8): a folder walk that tolerates what changes under it, and table
//! sizes and presence read from a vault-like database.

use std::fs;

use haex_crdt::rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use haex_crdt::rusqlite::Connection;

use super::scan::{folder_bytes, folder_has_data, free_in_file, table_bytes, table_has_data};

#[test]
fn a_folder_is_the_sum_of_its_files() {
    let dir = tempfile::tempdir().expect("dir");
    fs::write(dir.path().join("a"), [0u8; 10]).expect("a");
    fs::create_dir(dir.path().join("sub")).expect("sub");
    fs::write(dir.path().join("sub").join("b"), [0u8; 32]).expect("b");
    assert_eq!(folder_bytes(dir.path()).expect("folder bytes"), 42);
    assert!(folder_has_data(dir.path()).expect("folder data"));
}

#[test]
fn a_folder_that_does_not_exist_is_empty_and_no_error() {
    let dir = tempfile::tempdir().expect("dir");
    let missing = dir.path().join("missing");
    assert_eq!(folder_bytes(&missing).expect("missing folder bytes"), 0);
    assert!(!folder_has_data(&missing).expect("missing folder data"));
}

#[test]
fn a_folder_of_empty_files_has_no_data() {
    let dir = tempfile::tempdir().expect("dir");
    fs::write(dir.path().join("empty"), []).expect("empty");
    assert_eq!(folder_bytes(dir.path()).expect("empty folder bytes"), 0);
    assert!(!folder_has_data(dir.path()).expect("empty folder data"));
}

#[cfg(unix)]
#[test]
fn a_link_is_not_followed() {
    let outside = tempfile::tempdir().expect("outside");
    fs::write(outside.path().join("big"), [0u8; 100]).expect("big");
    let dir = tempfile::tempdir().expect("dir");
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).expect("link");
    std::os::unix::fs::symlink(outside.path().join("big"), dir.path().join("file")).expect("file");
    assert_eq!(folder_bytes(dir.path()).expect("folder bytes"), 0);
}

fn database() -> Connection {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE a_no_sync (id INTEGER PRIMARY KEY, note TEXT); \
         CREATE INDEX a_note ON a_no_sync (note); \
         CREATE TABLE b_no_sync (id INTEGER PRIMARY KEY);",
    )
    .expect("schema");
    conn
}

#[test]
fn a_table_has_data_when_it_has_a_row() {
    let conn = database();
    assert!(!table_has_data(&conn, "a_no_sync").expect("empty"));
    conn.execute("INSERT INTO a_no_sync (note) VALUES ('x')", [])
        .expect("insert");
    assert!(table_has_data(&conn, "a_no_sync").expect("row"));
    assert!(!table_has_data(&conn, "b_no_sync").expect("other"));
}

#[test]
fn a_missing_table_or_an_odd_name_has_no_data() {
    let conn = database();
    assert!(!table_has_data(&conn, "missing_no_sync").expect("missing"));
    assert!(!table_has_data(&conn, "a_no_sync\"; DROP TABLE b_no_sync; --").expect("odd"));
    assert!(table_has_data(&conn, "a_no_sync").is_ok());
    assert!(
        conn.prepare("SELECT 1 FROM b_no_sync").is_ok(),
        "b still there"
    );
}

#[test]
fn the_size_of_a_table_counts_its_pages_and_its_indexes() {
    let conn = database();
    assert_eq!(table_bytes(&conn, &[]).expect("none"), 0);
    let empty = table_bytes(&conn, &["a_no_sync"]).expect("empty");
    let big = "x".repeat(2000);
    for _ in 0..200 {
        conn.execute("INSERT INTO a_no_sync (note) VALUES (?1)", [&big])
            .expect("insert");
    }
    let filled = table_bytes(&conn, &["a_no_sync"]).expect("filled");
    assert!(filled > empty, "{filled} > {empty}");
    assert_eq!(
        table_bytes(&conn, &["missing_no_sync"]).expect("missing"),
        0
    );
}

#[test]
fn the_size_of_a_full_text_index_counts_its_shadow_tables() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE VIRTUAL TABLE f_no_sync USING fts5(text); \
         CREATE TABLE f_notes (id INTEGER PRIMARY KEY);",
    )
    .expect("schema");
    let big = "pendel ".repeat(300);
    for _ in 0..100 {
        conn.execute("INSERT INTO f_no_sync (text) VALUES (?1)", [&big])
            .expect("insert");
    }
    let counted = table_bytes(&conn, &["f_no_sync"]).expect("index bytes");
    let shadows: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(pgsize), 0) FROM dbstat WHERE name LIKE 'f\\_no\\_sync\\_%' ESCAPE '\\'",
            [],
            |row| row.get(0),
        )
        .expect("shadow bytes");
    assert!(shadows > 0, "the index has pages");
    assert_eq!(counted, u64::try_from(shadows).expect("positive"));
    let other = table_bytes(&conn, &["f_notes"]).expect("other table");
    assert!(
        other < counted,
        "a table that only shares the prefix keeps its own size"
    );
}

#[test]
fn free_pages_inside_the_file_are_counted() {
    let conn = database();
    let big = "x".repeat(2000);
    for _ in 0..200 {
        conn.execute("INSERT INTO a_no_sync (note) VALUES (?1)", [&big])
            .expect("insert");
    }
    assert_eq!(free_in_file(&conn).expect("none yet"), 0);
    conn.execute("DELETE FROM a_no_sync", []).expect("delete");
    assert!(free_in_file(&conn).expect("freed") > 0);
}

/// Allows only what the vault's read-only view (haex-crdt's `Database::read`) allows: reads, selects,
/// function calls, recursive CTEs and the `data_version` pragma FTS5 asks on every read;
/// `on = false` lifts the rule.
fn read_only(conn: &Connection, on: bool) {
    fn rule(context: AuthContext<'_>) -> Authorization {
        match context.action {
            AuthAction::Pragma {
                pragma_name,
                pragma_value: None,
            } if pragma_name.eq_ignore_ascii_case("data_version") => Authorization::Allow,
            AuthAction::Read { .. }
            | AuthAction::Select
            | AuthAction::Function { .. }
            | AuthAction::Recursive => Authorization::Allow,
            _ => Authorization::Deny,
        }
    }
    conn.authorizer(on.then_some(rule as fn(AuthContext<'_>) -> Authorization))
        .expect("set the authorizer");
}

#[test]
fn a_full_text_index_has_data_when_it_has_a_row_under_the_read_only_rule() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch("CREATE VIRTUAL TABLE f_no_sync USING fts5(text);")
        .expect("schema");
    read_only(&conn, true);
    assert!(!table_has_data(&conn, "f_no_sync").expect("empty"));
    read_only(&conn, false);
    conn.execute("INSERT INTO f_no_sync (text) VALUES ('Pendel')", [])
        .expect("insert");
    read_only(&conn, true);
    assert!(table_has_data(&conn, "f_no_sync").expect("row"));
}
