//! One hold scope per extension (spec 118, FR-007).

use super::*;
use crate::extensions::sql::test_support::{foreign, tf};

#[test]
fn the_scope_of_a_table_is_the_prefix_of_its_extension() {
    let holds = ExtensionHolds::new(crate::sync::column_signer::DeviceSigner::new());
    assert_eq!(holds.scope(&t("t:pages")), scoped());
    assert_eq!(
        holds.scope(&tf("f:events")),
        Some(foreign().to_string()),
        "each extension is a scope of its own"
    );
    assert_eq!(holds.scope("chat_threads"), None);
    assert_eq!(holds.scope("haex_deleted_rows"), None);
}

#[test]
fn a_held_extension_stops_neither_another_extension_nor_core_data() {
    let (a, b) = (Device::new(), Device::new());
    ddl(&a, PAGES);
    ddl(
        &a,
        &tf("CREATE TABLE f:events (id TEXT PRIMARY KEY NOT NULL, name TEXT)"),
    );
    ddl(
        &b,
        &tf("CREATE TABLE f:events (id TEXT PRIMARY KEY NOT NULL, name TEXT)"),
    );
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p1', 'one')");
    write(
        &a,
        &tf("INSERT INTO f:events (id, name) VALUES ('e1', 'launch')"),
    );
    write_thread(&a, "core");
    write(&a, "INSERT INTO t:pages (id, body) VALUES ('p2', 'two')");

    b.pull_from(&a);

    assert_eq!(
        held(&b),
        vec![
            (scoped(), HeldReason::MissingTable(t("t:pages"))),
            (scoped(), HeldReason::MissingTable(t("t:pages")))
        ]
    );
    assert_eq!(count(&b, &tf("SELECT COUNT(*) FROM f:events")), 1);
    assert_eq!(threads(&b), 1);
}
